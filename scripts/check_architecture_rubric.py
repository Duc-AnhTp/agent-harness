"""Validate the engineering rubric and compute evidence-bound review intervals.

No automatic merge, signature, or production acceptance. A reviewer records
semantic findings; the tool checks completeness, source identity and receipts.
"""
from pathlib import Path
import argparse
import hashlib
import json
import sys

import ci
import benchmark_compare_cli as benchmark

ROOT = Path(__file__).resolve().parents[1]
RUBRIC = 'configs/architecture_rubric.json'
PRINCIPLES = ('KISS', 'YAGNI', 'ROT', 'SOC', 'SRP', 'COH', 'COMP', 'DIP', 'CQS', 'FAST', 'POLA')
# Reviewed v1 policy. Change only with ADR and independent review.
POLICY_SHA256 = 'd881ab22197a4154a05fd441f232efc51195fbf20d14564f40b7556d0aba9fa5'
FACTORS = {'pass': 1, 'partial': .5, 'fail': 0, 'unverified': None}
CORE = frozenset(('build', 'format', 'clippy', 'tests', 'structure', 'code_boundaries',
    'code_boundaries_negative', 'architecture_negative', 'native_plan', 'native_plan_negative',
    'ci_evidence_negative', 'schema_v1', 'correctness_v2', 'audit_runtime_v3',
    'verification_dispatch_v4', 'maintenance_v5', 'accounting_v6', 'native_lifecycle_v8',
    'native_fault_plan', 'release_version', 'release_version_negative', 'benchmark_oracles',
    'contract', 'engines', 'third_party_notices', 'supply_chain', 'sqlite_query_contract',
    'rubric_definition', 'rubric_negative', 'source_unchanged', 'native_guardian_component',
    'native_fixture_capability', 'native_oracle_negative', 'native_fault_matrix',
    'native_controller_conformance'))


class RubricError(ValueError):
    pass


def require(condition, message):
    if not condition:
        raise RubricError(message)


def read_json(path):
    def unique(pairs):
        result = {}
        for key, value in pairs:
            require(key not in result, f'duplicate JSON key: {key}')
            result[key] = value
        return result
    return json.loads(path.read_text(encoding='utf-8'), object_pairs_hook=unique,
                      parse_constant=lambda value: (_ for _ in ()).throw(RubricError(value)))


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def text(value):
    return isinstance(value, str) and bool(value.strip())


def validate(rubric):
    require(rubric['schema_version'] == 1, 'unsupported rubric version')
    require(rubric['scoring'] == {'pass': 1, 'partial': .5, 'fail': 0, 'unverified': None,
            'overall_target': 9.0, 'per_principle_target': 8.5, 'principle_weighting': 'equal'},
            'scoring policy drift; separate architecture review required')
    require(tuple(p['id'] for p in rubric['principles']) == PRINCIPLES, 'principle inventory/order differs')
    gates = rubric['mandatory_gates']
    require(len(gates) == len(set(gates)) and set(gates) == CORE, 'mandatory gates differ')
    require(rubric['release_additional_gates'] == ['native_isolation_capability', 'native_live_capability'],
            'release additional gates differ')
    checks = set()
    for p in rubric['principles']:
        require(text(p['name']), 'principle name missing')
        require(len(p['checks']) == 3, f"{p['id']}: three indicators required")
        for index, (c, weight) in enumerate(zip(p['checks'], (4, 3, 3)), 1):
            require(c['id'] == f"{p['id']}-{index:02}" and c['id'] not in checks,
                    'criterion identity differs')
            require(type(c['weight']) is int and c['weight'] == weight, 'criterion weight differs')
            require(all(text(c[k]) for k in ('title', 'pass', 'partial', 'fail')), 'missing scoring anchor')
            require(len({c[k] for k in ('pass', 'partial', 'fail')}) == 3, 'indistinct scoring anchors')
            required = c['requires_gates']
            require(len(required) == len(set(required)) and set(required) <= CORE,
                    'unknown/duplicate criterion gate')
            checks.add(c['id'])
    require([c['id'] for c in rubric['hard_caps']] == [f'HC-{n:02}' for n in range(1, 6)], 'hard cap inventory differs')
    for cap, ceiling in zip(rubric['hard_caps'], (4, 5, 4, 4, 7)):
        require(cap['cap'] == ceiling and text(cap['trigger']), 'hard cap policy drift')
        require(cap['principles'] and set(cap['principles']) <= set(PRINCIPLES), 'invalid cap principles')
        require(cap['trigger_checks'] and set(cap['trigger_checks']) <= checks, 'invalid cap triggers')
    require(len(rubric['external_requirements']) == 3 and all(map(text, rubric['external_requirements'])),
            'external approval requirements missing')
    canonical = json.dumps(rubric, sort_keys=True, ensure_ascii=False, separators=(',', ':')).encode()
    require(hashlib.sha256(canonical).hexdigest() == POLICY_SHA256, 'reviewed rubric content drift')
    return rubric


def evidence_file(root, item):
    require(isinstance(item, dict) and set(item) == {'path', 'sha256'}, 'evidence must have path and sha256')
    relative = Path(item['path'])
    require(not relative.is_absolute() and '..' not in relative.parts, 'evidence must be repository relative')
    path = (root / relative).resolve()
    require(path.is_relative_to(root.resolve()) and path.is_file(), 'evidence missing or outside repository')
    require(sha(path) == item['sha256'], f'evidence hash differs: {relative}')
    return path


def validate_source_inventory(path, source):
    require(path.is_file() and path.resolve().is_relative_to(path.parent.resolve()), 'missing/outside source inventory')
    inventory = read_json(path)
    rows = inventory['files']
    require(isinstance(rows, list) and rows, 'missing source inventory')
    names = [row['path'] for row in rows]
    require(names == sorted(set(names)), 'source inventory paths are not unique and ordered')
    for row in rows:
        require(set(row) == {'path', 'sha256'} and valid_sha(row['sha256']), 'invalid source inventory row')
        path_name = Path(row['path'])
        require(not path_name.is_absolute() and '..' not in path_name.parts, 'unsafe source inventory path')
    digest = hashlib.sha256(json.dumps(rows, sort_keys=True, separators=(',', ':')).encode()).hexdigest()
    require(digest == inventory['sha256'] == source, 'source inventory hash differs')
    return rows


def valid_sha(value):
    return isinstance(value, str) and len(value) == 64 and all(c in '0123456789abcdef' for c in value)


def collect_gates(root, refs, source):
    statuses = {}
    for ref in refs:
        receipt = evidence_file(root, ref)
        report = read_json(receipt)
        require(report.get('complete') is True and report.get('schema_version') == 2,
                'receipt incomplete or legacy schema; rerun CI for current evidence')
        require(report.get('running_gate') is None, 'receipt still has an active gate')
        require(report.get('source_before_sha256') == source == report.get('source_after_sha256'), 'receipt source differs')
        before = validate_source_inventory(receipt.parent / 'source_before.json', source)
        after = validate_source_inventory(receipt.parent / 'source_after.json', source)
        require(before == after, 'source inventories differ')
        names = [row['name'] for row in report['checks']]
        require(len(names) == len(set(names)), 'duplicate gate in receipt')
        require(names == report['requested_gates'] and set(names) <= CORE | ci.NATIVE_BINARY_GATES,
                'receipt requested gate inventory differs')
        require('source_unchanged' in names, 'receipt missing source_unchanged gate')
        local = {row['name']: row['status'] for row in report['checks']}
        require(local['source_unchanged'] == 'passed', 'receipt source_unchanged gate did not pass')
        require(report['all_requested_gates_passed'] is all(value == 'passed' for value in local.values()),
                'receipt summary differs from individual gates')
        if any(local.get(name) == 'passed' for name in ci.RUST_GATES):
            channel = ci.pinned_toolchain(root)
            require(report.get('toolchain_channel') == channel and
                    ci.toolchain_failure(channel, report.get('rustc'), report.get('cargo')) is None,
                    'passed Rust gate requires the pinned toolchain')
        if any(local.get(name) == 'passed' for name in ci.NATIVE_BINARY_GATES):
            binary = report.get('native_binary')
            require(local.get('build') == 'passed' and isinstance(binary, dict)
                    and text(binary.get('path')) and valid_sha(binary.get('sha256')),
                    'native gate pass requires a successful same-run build identity')
        for row in report['checks']:
            name, status, code = row['name'], row['status'], row['exit_code']
            require(status in ('passed', 'failed', 'unavailable') and type(code) is int,
                    'invalid gate status')
            require((status == 'passed') == (code == 0), 'contradictory gate exit code')
            require(isinstance(row['command'], list) and row['command'] and all(text(arg) for arg in row['command']),
                    'missing gate command')
            log = Path(row['log'])
            require(not log.is_absolute() and '..' not in log.parts and log == Path(f'{name}.txt'), 'unsafe or mismatched log path')
            log_path = (receipt.parent / log).resolve()
            require(log_path.is_relative_to(receipt.parent) and log_path.is_file(), 'missing gate log')
            require(type(row['log_bytes']) is int and log_path.stat().st_size == row['log_bytes']
                    and valid_sha(row['log_sha256']) and sha(log_path) == row['log_sha256'], 'gate log hash or length differs')
            # Failed gate evidence cannot be masked by adding a second receipt.
            prev = statuses.get(name, 'unavailable')
            statuses[name] = ('failed' if 'failed' in (status, prev) else
                              'passed' if 'passed' in (status, prev) else 'unavailable')
    return statuses


def measured_benchmark(root, ref):
    if ref is None:
        return {'status': 'unverified', 'reason': 'no current compiled comparison receipt'}
    receipt = evidence_file(root, ref)
    result = benchmark.verify_report(read_json(receipt), root)
    return result


def evaluate(rubric, assessment, root, source):
    validate(rubric)
    require(assessment['schema_version'] == 1 and assessment['source_sha256'] == source,
            'assessment is stale or wrong schema')
    require(assessment['rubric_sha256'] == sha(root / RUBRIC), 'assessment rubric differs')
    require(text(assessment['reviewer']) and text(assessment['scope']), 'reviewer/scope missing')
    entries = assessment['checks']
    expected = {c['id'] for p in rubric['principles'] for c in p['checks']}
    ids = [e['id'] for e in entries]
    require(len(ids) == len(expected) and set(ids) == expected, 'missing/duplicate assessment indicators')
    by_id = {e['id']: e for e in entries}
    gates = collect_gates(root, assessment['ci_receipts'], source)
    scores, results, debt, failed = [], [], [], []
    for p in rubric['principles']:
        lower = upper = 0.0
        for c in p['checks']:
            e = by_id[c['id']]
            status = e['status']
            require(status in FACTORS and text(e['rationale']), 'invalid status or missing rationale')
            refs = e['evidence']
            require(isinstance(refs, list) and (status == 'unverified' or refs), 'scored indicator requires evidence')
            for ref in refs:
                evidence_file(root, ref)
            if status == 'partial':
                require(text(e.get('debt_id')) and text(e.get('owner')) and text(e.get('exit_criteria')),
                        'partial credit requires bounded debt, owner and exit criteria')
                require(e.get('existing_debt') is True, 'new debt cannot receive partial credit')
                debt.append(c['id'])
            missing = [name for name in c['requires_gates'] if gates.get(name) != 'passed']
            # Confirmed failures remain failures even when test tooling is missing.
            effective = 'unverified' if status in ('pass', 'partial') and missing else status
            if effective == 'fail':
                failed.append(c['id'])
            factor = FACTORS[effective]
            lower += 0 if factor is None else c['weight'] * factor
            upper += c['weight'] if factor is None else c['weight'] * factor
            results.append({'id': c['id'], 'claimed_status': status, 'status': effective,
                            'missing_gates': missing, 'weight': c['weight']})
        scores.append({'id': p['id'], 'lower': lower, 'upper': upper})
    caps = [cap for cap in rubric['hard_caps'] if set(cap['trigger_checks']) & set(failed)]
    for score in scores:
        for cap in caps:
            if score['id'] in cap['principles']:
                score['lower'] = min(score['lower'], cap['cap'])
                score['upper'] = min(score['upper'], cap['cap'])
        score['score'] = score['lower'] if score['lower'] == score['upper'] else None
    complete = all(r['status'] != 'unverified' for r in results)
    low = sum(s['lower'] for s in scores) / len(scores)
    high = sum(s['upper'] for s in scores) / len(scores)
    missing = sorted(g for g in CORE if gates.get(g) != 'passed')
    performance = measured_benchmark(root, assessment.get('benchmark_receipt'))
    blockers = []
    if performance['status'] != 'passed': blockers.append('compiled_benchmark_not_passed')
    if not complete: blockers.append('unverified_indicators')
    if failed: blockers.append('confirmed_violations')
    if caps: blockers.append('active_hard_caps')
    if missing: blockers.append('mandatory_gates_not_passed')
    if low < 9 or any(s['lower'] < 8.5 for s in scores): blockers.append('score_threshold_not_met')
    return {'schema_version': 1, 'source_sha256': source, 'scope': assessment['scope'],
            'principles': scores, 'indicators': results, 'score': round(low, 4) if complete else None,
            'score_interval': [round(low, 4), round(high, 4)], 'confirmed_failures': failed,
            'active_hard_caps': [c['id'] for c in caps], 'existing_debt': debt,
            'missing_mandatory_gates': missing, 'compiled_benchmark': performance, 'blockers': blockers,
            'adjudication': 'blocked' if blockers else 'eligible_for_external_review_only',
            'merge_approved': False, 'production_accepted': False,
            'external_requirements_not_verified_by_tool': rubric['external_requirements']}


def template(rubric, source, root):
    return {'schema_version': 1, 'source_sha256': source, 'rubric_sha256': sha(root / RUBRIC),
            'reviewer': '', 'scope': 'architecture foundation only', 'ci_receipts': [], 'benchmark_receipt': None,
            'checks': [{'id': c['id'], 'status': 'unverified', 'rationale': 'Not yet reviewed', 'evidence': []}
                       for p in rubric['principles'] for c in p['checks']]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group()
    group.add_argument('--assessment', type=Path)
    group.add_argument('--template', action='store_true')
    args = parser.parse_args()
    try:
        rubric = validate(read_json(ROOT / RUBRIC))
        if not (args.assessment or args.template):
            print('PASS: 11 principles, 33 anchored indicators, 5 hard caps and mandatory gate policy')
            return 0
        source = ci.source_binding()['sha256']
        if args.template:
            print(json.dumps(template(rubric, source, ROOT), ensure_ascii=False, indent=2))
            return 0
        result = evaluate(rubric, read_json(args.assessment), ROOT, source)
        print(json.dumps(result, ensure_ascii=False, indent=2))
        return 0 if not result['blockers'] else 1
    except (OSError, ValueError, TypeError, KeyError, AttributeError) as error:
        print(f'FAIL: {error}', file=sys.stderr)
        return 1


if __name__ == '__main__':
    raise SystemExit(main())
