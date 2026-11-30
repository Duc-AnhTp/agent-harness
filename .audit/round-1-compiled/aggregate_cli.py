"""Apply the frozen confirmation plan to ALL same-binary benchmark trials.

This only aggregates existing observations; it never runs, drops or edits a trial.
Run from any working directory after both source reports are complete.
"""
from pathlib import Path
import datetime
import hashlib
import json
import sys

DIRECTORY = Path(__file__).resolve().parent
sys.path.insert(0, str(DIRECTORY.parents[1] / 'scripts'))
from benchmark_compare_cli import compare, summarize, write_report


def load(name):
    return json.loads((DIRECTORY / name).read_text(encoding='utf-8'))


def sha(name):
    return hashlib.sha256((DIRECTORY / name).read_bytes()).hexdigest()


def main():
    plan = load('benchmark_confirmation_plan.json')
    first_name = plan['existing_complete_report']
    second_name = plan['additional_report']
    first, second = load(first_name), load(second_name)
    if sha(first_name) != plan['existing_report_sha256']:
        raise ValueError('initial same-binary evidence changed after confirmation plan')
    for report in (first, second):
        if not report['complete'] or report.get('failure'):
            raise ValueError('incomplete or invalid measurement batch')
        if report['inputs'] != plan['inputs'] or report['harness_sha256'] != plan['harness_sha256']:
            raise ValueError('different source, binary or harness cannot be pooled')
        if report['operations_per_trial'] != plan['operations_per_trial'] or report['threshold_percent'] != 3.0:
            raise ValueError('workload or threshold changed')
    if first['environment'] != second['environment']:
        raise ValueError('recorded environments differ')
    if second['trials_per_version_per_worker'] != plan['additional_paired_trials']:
        raise ValueError('confirmation trial count differs from prespecified plan')
    combined = dict(first)
    combined.update({
        'complete': False,
        'trials_per_version_per_worker': plan['total_pairs_per_worker'],
        'aggregation_rule': plan['aggregate_rule'],
        'confirmation_plan_sha256': sha('benchmark_confirmation_plan.json'),
        'aggregation_script_sha256': sha('aggregate_cli.py'),
        'source_reports': [{'path': name, 'sha256': sha(name)} for name in (first_name, second_name)],
        'trials': {}, 'summaries': {}, 'comparisons': {},
        'order': [*first['order'], *[
            dict(item, pair=item['pair'] + first['trials_per_version_per_worker'])
            for item in second['order']
        ]],
    })
    observations = 0
    for workers in ('1', '4'):
        combined['trials'][workers] = {}
        combined['summaries'][workers] = {}
        for label in ('baseline', 'candidate'):
            rows = first['trials'][workers][label] + second['trials'][workers][label]
            if len(rows) != plan['total_pairs_per_worker']:
                raise ValueError('missing paired trials')
            for row in rows:
                if row['operations'] != plan['operations_per_trial'] or len(row['samples']) != row['operations']:
                    raise ValueError('missing latency samples')
            combined['trials'][workers][label] = rows
            combined['summaries'][workers][label] = summarize(rows)
            observations += sum(len(row['samples']) for row in rows)
        summary = combined['summaries'][workers]
        combined['comparisons'][workers] = compare(summary['baseline'], summary['candidate'])
    if observations != plan['total_measured_operations']:
        raise ValueError('aggregate did not retain every prespecified observation')
    combined['total_measured_operations'] = observations
    combined['measured_zero_regression_passed'] = all(
        item['measured_metrics_passed'] for item in combined['comparisons'].values())
    combined['complete'] = True
    combined['completed_at'] = datetime.datetime.now(datetime.timezone.utc).isoformat()
    write_report(DIRECTORY / 'benchmark_cli.json', combined)
    print(json.dumps({key: combined[key] for key in (
        'total_measured_operations', 'summaries', 'comparisons', 'measured_zero_regression_passed'
    )}, indent=2))
    return 0 if combined['measured_zero_regression_passed'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
