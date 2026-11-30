"""Adversarial tests of the scoring rules; synthetic receipts are test inputs only."""
import copy
import json
import hashlib
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import check_architecture_rubric as score
import ci
from test_benchmark_cli import synthetic_comparison


class RubricTests(unittest.TestCase):
    def setUp(self):
        self.tmp = TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.rubric = score.read_json(score.ROOT / score.RUBRIC)
        p = self.root / score.RUBRIC
        p.parent.mkdir()
        p.write_bytes((score.ROOT / score.RUBRIC).read_bytes())
        pin = self.root / 'rust-toolchain.toml'
        pin.write_bytes((score.ROOT / pin.name).read_bytes())
        self.inventory = [{'path': score.RUBRIC, 'sha256': score.sha(p)},
                          {'path': pin.name, 'sha256': score.sha(pin)}]
        self.source = hashlib.sha256(json.dumps(self.inventory, sort_keys=True, separators=(',', ':')).encode()).hexdigest()
        self.assessment = score.template(self.rubric, self.source, self.root)
        self.assessment['reviewer'] = 'test reviewer'
        self.assessment['scope'] = 'test scope'
        self.evidence = self.root / 'evidence.txt'
        self.evidence.write_text('synthetic evidence, not a real test run')

    def ref(self, p):
        return {'path': p.relative_to(self.root).as_posix(), 'sha256': score.sha(p)}

    def mark(self, index, status, **extra):
        self.assessment['checks'][index].update(status=status, rationale='test rationale',
            evidence=[self.ref(self.evidence)], **extra)

    def receipt(self, gates, *, source=None, complete=True, code=None):
        target = self.root / 'receipt.json'
        source = source or self.source
        gates = dict(gates)
        gates['source_unchanged'] = 'passed'
        for name in ('source_before.json', 'source_after.json'):
            (self.root / name).write_text(json.dumps({'files': self.inventory, 'sha256': source}))
        rows = [ci.gate_record(self.root, name, ['synthetic-test-command'],
                               (0 if status == 'passed' else 1) if code is None or name == 'source_unchanged' else code,
                               'synthetic log', status, 0) for name, status in gates.items()]
        target.write_text(json.dumps({'schema_version': 2, 'complete': complete,
            'source_before_sha256': source, 'source_after_sha256': source,
            'requested_gates': list(gates), 'all_requested_gates_passed': all(s == 'passed' for s in gates.values()),
            'toolchain_channel': ci.pinned_toolchain(self.root),
            'rustc': 'rustc 1.100.0 (synthetic)', 'cargo': 'cargo 1.100.0 (synthetic)',
            'running_gate': None,
            'native_binary': {'path': 'synthetic-harness', 'sha256': 'a' * 64}, 'checks': rows}))
        self.assessment['ci_receipts'] = [self.ref(target)]
        return target

    def mutate_receipt(self, target, change):
        value = json.loads(target.read_text())
        change(value)
        target.write_text(json.dumps(value))
        self.assessment['ci_receipts'] = [self.ref(target)]

    def attach_benchmark(self):
        target = self.root / 'benchmark.json'
        target.write_text(json.dumps(synthetic_comparison(self.root)))
        self.assessment['benchmark_receipt'] = self.ref(target)

    def result(self):
        return score.evaluate(self.rubric, self.assessment, self.root, self.source)

    def test_definition(self):
        self.assertEqual(len(score.validate(self.rubric)['principles']), 11)

    def test_threshold_cannot_be_lowered(self):
        self.rubric['scoring']['overall_target'] = 8
        with self.assertRaisesRegex(score.RubricError, 'scoring policy'):
            score.validate(self.rubric)

    def test_missing_principle(self):
        self.rubric['principles'].pop()
        with self.assertRaisesRegex(score.RubricError, 'principle inventory'):
            score.validate(self.rubric)

    def test_mandatory_gate_cannot_be_removed(self):
        self.rubric['mandatory_gates'].remove('tests')
        with self.assertRaisesRegex(score.RubricError, 'mandatory gates'):
            score.validate(self.rubric)

    def test_unknown_is_interval_not_a_grade(self):
        r = self.result()
        self.assertIsNone(r['score'])
        self.assertEqual(r['score_interval'], [0, 10])
        self.assertEqual(r['adjudication'], 'blocked')

    def test_claimed_pass_without_required_gate_is_unverified(self):
        self.mark(1, 'pass')
        r = self.result()
        self.assertEqual(r['indicators'][1]['status'], 'unverified')
        self.assertIn('code_boundaries', r['indicators'][1]['missing_gates'])

    def test_declared_pass_requires_evidence(self):
        self.assessment['checks'][0]['status'] = 'pass'
        with self.assertRaisesRegex(score.RubricError, 'requires evidence'):
            self.result()

    def test_stale_assessment(self):
        self.assessment['source_sha256'] = 'b' * 64
        with self.assertRaisesRegex(score.RubricError, 'stale'):
            self.result()

    def test_stale_receipt(self):
        self.receipt({'tests': 'passed'}, source='b' * 64)
        with self.assertRaisesRegex(score.RubricError, 'receipt source differs'):
            self.result()

    def test_unfinished_receipt(self):
        self.receipt({'tests': 'passed'}, complete=False)
        with self.assertRaisesRegex(score.RubricError, 'incomplete'):
            self.result()

    def test_fake_pass_exit_code(self):
        self.receipt({'tests': 'passed'}, code=1)
        with self.assertRaisesRegex(score.RubricError, 'contradictory'):
            self.result()

    def test_missing_log(self):
        self.receipt({'tests': 'passed'})
        (self.root / 'tests.txt').unlink()
        with self.assertRaisesRegex(score.RubricError, 'missing gate log'):
            self.result()

    def test_changed_evidence(self):
        self.mark(0, 'pass')
        self.evidence.write_text('changed')
        with self.assertRaisesRegex(score.RubricError, 'hash differs'):
            self.result()

    def test_duplicate_indicator(self):
        self.assessment['checks'][1] = copy.deepcopy(self.assessment['checks'][0])
        with self.assertRaisesRegex(score.RubricError, 'missing/duplicate'):
            self.result()

    def test_partial_cannot_hide_new_debt(self):
        self.mark(0, 'partial', debt_id='D-1', owner='test', exit_criteria='test', existing_debt=False)
        with self.assertRaisesRegex(score.RubricError, 'new debt'):
            self.result()

    def test_partial_requires_exit_criteria(self):
        self.mark(0, 'partial', existing_debt=True)
        with self.assertRaisesRegex(score.RubricError, 'bounded debt'):
            self.result()

    def test_partial_weight(self):
        self.mark(0, 'partial', debt_id='D-1', owner='test', exit_criteria='test', existing_debt=True)
        r = self.result()
        self.assertEqual(r['principles'][0]['lower'], 2)
        self.assertEqual(r['principles'][0]['upper'], 8)

    def test_confirmed_fail_applies_cap_even_with_missing_gates(self):
        idx = next(i for i, e in enumerate(self.assessment['checks']) if e['id'] == 'CQS-01')
        self.mark(idx, 'fail')
        r = self.result()
        self.assertIn('HC-02', r['active_hard_caps'])
        self.assertLessEqual(next(p for p in r['principles'] if p['id'] == 'CQS')['upper'], 5)
        self.assertIn('confirmed_violations', r['blockers'])

    def test_all_pass_only_eligible_for_external_review(self):
        for i in range(33):
            self.mark(i, 'pass')
        self.receipt(dict.fromkeys(score.CORE, 'passed'))
        r = self.result()
        self.assertEqual(r['score'], 10)
        self.assertEqual(r['adjudication'], 'blocked')
        self.assertIn('compiled_benchmark_not_passed', r['blockers'])
        self.attach_benchmark()
        r = self.result()
        self.assertEqual(r['adjudication'], 'eligible_for_external_review_only')
        self.assertFalse(r['merge_approved'])
        self.assertFalse(r['production_accepted'])

    def test_incorrect_toolchain_cannot_certify_passed_rust_gate(self):
        target = self.receipt({'tests': 'passed'})
        self.mutate_receipt(target, lambda r: r.update(rustc='rustc 1.99.0 (test)', cargo='cargo 1.99.0 (test)'))
        with self.assertRaisesRegex(score.RubricError, 'pinned toolchain'):
            self.result()

    def test_completed_receipt_cannot_have_active_gate(self):
        target = self.receipt({'tests': 'passed'})
        self.mutate_receipt(target, lambda r: r.update(running_gate='tests'))
        with self.assertRaisesRegex(score.RubricError, 'active gate'):
            self.result()

    def test_missing_toolchain_metadata_cannot_certify_passed_rust_gate(self):
        target = self.receipt({'tests': 'passed'})
        self.mutate_receipt(target, lambda r: r.pop('rustc'))
        with self.assertRaisesRegex(score.RubricError, 'pinned toolchain'):
            self.result()

    def test_missing_mandatory_gate_blocks_even_with_high_score(self):
        for i in range(33):
            self.mark(i, 'pass')
        self.receipt(dict.fromkeys(score.CORE - {'supply_chain'}, 'passed'))
        r = self.result()
        self.assertEqual(r['score'], 10)
        self.assertEqual(r['adjudication'], 'blocked')
        self.assertIn('supply_chain', r['missing_mandatory_gates'])

    def test_receipt_unavailable_not_passed(self):
        self.mark(1, 'pass')
        self.receipt({'code_boundaries': 'unavailable'})
        self.assertEqual(self.result()['indicators'][1]['status'], 'unverified')

    def test_log_mutation_after_receipt_is_rejected(self):
        self.receipt({'tests': 'passed'})
        (self.root / 'tests.txt').write_text('altered log!!')
        with self.assertRaisesRegex(score.RubricError, 'log hash or length'):
            self.result()

    def test_same_length_log_mutation_is_rejected(self):
        self.receipt({'tests': 'passed'})
        (self.root / 'tests.txt').write_text('synthetic bad')
        with self.assertRaisesRegex(score.RubricError, 'log hash or length'):
            self.result()

    def test_source_inventory_is_not_just_a_claimed_hash(self):
        self.receipt({'tests': 'passed'})
        path = self.root / 'source_after.json'
        value = json.loads(path.read_text())
        value['files'][0]['sha256'] = 'f' * 64
        path.write_text(json.dumps(value))
        with self.assertRaisesRegex(score.RubricError, 'inventory hash differs'):
            self.result()

    def test_native_gate_requires_successful_build_in_same_receipt(self):
        self.receipt({'native_fault_matrix': 'passed'})
        with self.assertRaisesRegex(score.RubricError, 'same-run build'):
            self.result()

    def test_legacy_receipt_cannot_certify_current_snapshot(self):
        path = self.receipt({'tests': 'passed'})
        self.mutate_receipt(path, lambda v: v.update(schema_version=1))
        with self.assertRaisesRegex(score.RubricError, 'legacy schema'):
            self.result()

    def test_requested_gate_cannot_be_removed_from_receipt(self):
        path = self.receipt({'tests': 'passed'})
        self.mutate_receipt(path, lambda v: v['checks'].pop(0))
        with self.assertRaisesRegex(score.RubricError, 'gate inventory differs'):
            self.result()

    def test_reviewed_rubric_cannot_remove_criterion_gate(self):
        self.rubric['principles'][0]['checks'][1]['requires_gates'] = []
        with self.assertRaisesRegex(score.RubricError, 'reviewed rubric content drift'):
            score.validate(self.rubric)


if __name__ == '__main__':
    unittest.main(verbosity=2)
