"""Test role-specific fault projection validation, not subprocess outcomes."""
import copy
import unittest
from run_native_fault_matrix import FAULTS, checkpoint_projection, validate_checkpoint


class FaultPlanTests(unittest.TestCase):
    def test_new_plan_has_32_predeclared_cases(self):
        self.assertEqual(len(FAULTS), 14)
        self.assertEqual(len(set(FAULTS)), 14)
        self.assertEqual(len([p for p in FAULTS if p.startswith('checker-')]), 6)
        self.assertEqual(4 + 2 * len(FAULTS), 32)

    def test_checker_requires_finished_builder_and_separate_progression(self):
        expected = [('prepared', 0), ('claimed', 0), ('claimed', 0),
                    ('exited', 2), ('effect_confirmed', 3), ('terminal', 4)]
        for point, (state, observations) in zip(FAULTS[-6:], expected):
            with self.subTest(point=point):
                p = checkpoint_projection(point)
                self.assertEqual(p['run_state'], 'awaiting_verification')
                self.assertEqual(p['builder_state'], 'terminal')
                self.assertEqual(p['builder_observations'], 4)
                self.assertEqual((p['checker_state'], p['checker_observations']), (state, observations))
                self.assertEqual(p['counts']['checker_claims'], int(point != 'checker-after-intent'))
                self.assertEqual(p['counts']['native_operations'], 2)
                self.assertEqual(p['counts']['acceptance_decisions'], 0)

    def test_validator_detects_wrong_role_or_fabricated_terminal_proof(self):
        point = 'checker-after-spawn'
        projection = checkpoint_projection(point)
        case = {'fault': point, 'checkpoint_projection': projection}
        summary = {'run_state': 'awaiting_verification', 'counts': projection['counts'], 'operations': [
            {'role': 'builder', 'state': 'terminal', 'observations': 4, 'process_identity': 'identity', 'usage_complete': 1, 'teardown_confirmed': 1, 'effect_digest': 'digest'},
            {'role': 'verification', 'state': 'claimed', 'observations': 0, 'process_identity': None, 'usage_complete': 0, 'teardown_confirmed': 0, 'effect_digest': None},
        ]}
        effect = {'present': True, 'value': 1}
        self.assertFalse(validate_checkpoint(case, summary, effect))
        missing = copy.deepcopy(summary)
        missing['operations'].pop()
        self.assertTrue(validate_checkpoint(case, missing, effect))
        false_proof = copy.deepcopy(summary)
        false_proof['operations'][1]['teardown_confirmed'] = 1
        self.assertTrue(validate_checkpoint(case, false_proof, effect))
        false_decision = copy.deepcopy(summary)
        false_decision['counts']['acceptance_decisions'] = 1
        self.assertTrue(validate_checkpoint(case, false_decision, effect))
        self.assertTrue(validate_checkpoint(case, summary, {'present': True, 'value': 2}))


if __name__ == '__main__':
    unittest.main(verbosity=2)
