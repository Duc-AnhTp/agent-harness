"""An unavailable required native capability is a non-successful gate (exit125)."""
import argparse
import json
from pathlib import Path
import re
import subprocess


# These five behavior cases are the reviewed Linux transport contract. The
# ignored crash helper is invoked by a parent test, not counted separately.
CONTROLLER_CASES = frozenset((
    'singleton_lifetime_permissions_authenticated_command_and_restart',
    'incorrect_secret_cannot_reach_command_handler',
    'oversized_unauthenticated_frame_and_slow_client_are_bounded',
    'controller_survives_abrupt_restart',
    'response_limit_is_enforced_before_writing_a_frame',
))


def capability_available(report, required):
    if not isinstance(report, dict) or type(report.get('schema_version')) is not int or report['schema_version'] != 1:
        raise ValueError('unsupported capability probe schema')
    values = {
        'fixture': report['controlled_fixture']['available'],
        'controller': report['controller']['available'],
        'isolation': report['restricted']['available'],
        'live': report['live_execution_enabled'],
    }
    if any(type(value) is not bool for value in values.values()):
        raise ValueError('capability flags must be booleans')
    if values['isolation'] and (report['restricted'].get('protects_control_state') is not True
                                or report['restricted'].get('contains_descendants') is not True):
        raise ValueError('restricted capability lacks required containment proof')
    return values[required]


def controller_cases_passed(output):
    # Cargo exit 0 alone can mean zero matching tests. Require explicit test
    # observations and one successful aggregate result for the selected target.
    cases = re.findall(r'^test ([A-Za-z0-9_:]+) \.\.\. ok\s*$', output, re.M)
    summaries = re.findall(r'^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured;', output, re.M)
    return (len(cases) == len(set(cases)) and CONTROLLER_CASES <= set(cases)
            and len(summaries) == 1 and tuple(map(int, summaries[0])) == (len(cases), 0, 0, 0))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--require', choices=('fixture', 'controller', 'isolation', 'live'), required=True)
    parser.add_argument('--codex', type=Path)
    parser.add_argument('--test-controller', action='store_true',
                        help='Run explicitly ignored AF_UNIX conformance cases when capability is available')
    args = parser.parse_args()
    if args.test_controller and args.require != 'controller':
        parser.error('--test-controller requires --require controller')
    command = [str(args.binary.resolve()), 'native', 'probe']
    if args.codex:
        command.extend(['--codex', str(args.codex.resolve())])
    result = {'schema_version': 1, 'status': 'failed', 'required_capability': args.require}
    try:
        completed = subprocess.run(command, text=True, encoding='utf-8', capture_output=True, timeout=30)
        if completed.returncode:
            result.update(reason='capability_probe_failed', exit_code=completed.returncode)
        else:
            report = json.loads(completed.stdout)
            available = capability_available(report, args.require)
            result.update(status='passed' if available else 'unavailable', probe=report)
            if available and args.test_controller:
                test_command = ['cargo', 'test', '-p', 'harness-adapters', '--test', 'native_control',
                                '--locked', '--', '--ignored', '--skip', 'controller_crash_helper',
                                '--format', 'pretty', '--color', 'never']
                test = subprocess.run(test_command, text=True, encoding='utf-8', errors='replace',
                                      stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300,
                                      cwd=Path(__file__).resolve().parents[1])
                result['conformance'] = {'command': test_command, 'exit_code': test.returncode,
                                         'output': test.stdout}
                if test.returncode or not controller_cases_passed(test.stdout):
                    result.update(status='failed', reason='controller_cases_incomplete_or_failed')
    except (OSError, subprocess.SubprocessError, ValueError, TypeError, KeyError, AttributeError) as error:
        result.update(status='failed', reason='invalid_or_unavailable_probe_execution', error_type=type(error).__name__)
    print(json.dumps(result, indent=2))
    return {'passed': 0, 'unavailable': 125, 'failed': 1}[result['status']]


if __name__ == '__main__':
    raise SystemExit(main())
