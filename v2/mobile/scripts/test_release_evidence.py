import importlib.util
import fnmatch
import json
from pathlib import Path
import re
import tempfile
import unittest

spec = importlib.util.spec_from_file_location('evidence', Path(__file__).with_name('release-evidence.py'))
evidence = importlib.util.module_from_spec(spec)
spec.loader.exec_module(evidence)


class Evidence(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.receipt = self.root / 'publish.json'

    def test_failed_upload_never_claims_success_from_a_tee_file(self):
        for content in ['', '{', json.dumps({'track': 'internal'})]:
            self.receipt.write_text(content)
            for outcome in ['failure', 'cancelled']:
                summary = evidence.publish_summary(outcome, self.receipt, 'internal', 'draft', '')
                self.assertNotIn('Uploaded', summary)
                self.assertIn('not confirmed', summary)

    def test_skipped_upload_needs_no_receipt_or_version(self):
        for outcome in ['', 'skipped']:
            self.assertEqual(evidence.publish_summary(outcome, self.receipt, 'internal', 'draft', ''),
                             '- Play upload did not run.')

    def test_success_requires_a_complete_matching_receipt(self):
        valid = {'package': 'com.atvoptimizer.mobile', 'track': 'internal', 'status': 'draft',
                 'version_code': 1003, 'aab_sha256': 'a' * 64}
        for content in ['', '{}', '{', json.dumps({**valid, 'track': 'alpha'}),
                        json.dumps({**valid, 'version_code': 1002}),
                        json.dumps({**valid, 'aab_sha256': ''})]:
            self.receipt.write_text(content)
            with self.assertRaises(ValueError):
                evidence.publish_summary('success', self.receipt, 'internal', 'draft', '1003')
        self.receipt.write_text(json.dumps(valid))
        result = evidence.publish_summary('success', self.receipt, 'internal', 'draft', '1003')
        self.assertIn('Uploaded versionCode 1003', result)
        self.assertIn('not a rollout', result)
        self.assertIn("No What's new text was set.", result)

    def test_success_reports_whats_new(self):
        self.receipt.write_text(json.dumps({
            'package': 'com.atvoptimizer.mobile', 'track': 'internal,alpha', 'status': 'completed',
            'version_code': 1021, 'aab_sha256': 'a' * 64,
            'release_notes': {'language': 'en-US', 'characters': 498}}))
        result = evidence.publish_summary('success', self.receipt, 'internal,alpha', 'completed', '1021')
        self.assertIn("- What's new (en-US): 498 characters.", result)
        self.assertNotIn('No What', result)

    def report(self, counts, content=''):
        (self.root / 'TEST-example.xml').write_text(f'<testsuite {counts}>{content}</testsuite>')

    def test_junit_requires_real_executed_tests(self):
        with self.assertRaisesRegex(ValueError, 'No Kotlin JUnit'):
            evidence.junit_summary(self.root)
        for counts in ['tests="0" failures="0" errors="0"',
                       'tests="2" skipped="2" failures="0" errors="0"']:
            self.report(counts)
            with self.assertRaisesRegex(ValueError, 'actually ran'):
                evidence.junit_summary(self.root)

    def test_junit_rejects_failure_errors_and_invalid_counts(self):
        for counts in ['tests="2" failures="1" errors="0"',
                       'tests="2" failures="0" errors="1"',
                       'tests="2" skipped="3" failures="0" errors="0"',
                       'tests="-1" failures="0" errors="0"']:
            self.report(counts)
            with self.assertRaises(ValueError):
                evidence.junit_summary(self.root)
        self.report('tests="2" failures="0" errors="0"', '<testcase><failure/></testcase>')
        with self.assertRaises(ValueError):
            evidence.junit_summary(self.root)

    def test_junit_records_passed_and_skipped_tests(self):
        self.report('tests="33" skipped="1" failures="0" errors="0"')
        self.assertEqual(evidence.junit_summary(self.root),
                         'Kotlin JVM tests: 32 passed, 1 skipped in 1 reports.')


class WorkflowCoverage(unittest.TestCase):
    def test_mobile_inputs_trigger_pr_and_main_smoke(self):
        root = Path(__file__).resolve().parents[3]
        workflow = (root / '.github/workflows/mobile-play-release.yml').read_text()
        for event, following in [('push', 'pull_request'), ('pull_request', 'workflow_dispatch')]:
            event_block = workflow.split(f'  {event}:\n', 1)[1].split(f'  {following}:', 1)[0]
            patterns = re.findall(r"^      - '([^']+)'$", event_block.split('    paths:\n', 1)[1], re.M)
            for source in [
                'v2/mobile/tauri-plugin-atv-adb/android/src/main/java/DiscoveryLogic.kt',
                'v2/mobile/tauri-plugin-atv-billing/android/build.gradle.kts',
                'v2/mobile/src-tauri/gen/android/app/src/main/AndroidManifest.xml',
                'v2/mobile/src-tauri/src/lib.rs', 'v2/mobile/src/App.svelte',
                'v2/shared/components/HelpTip.svelte', 'v2/crates/core/src/lib.rs',
                'v2/vendor/adb_client/src/lib.rs', 'v2/Cargo.toml', 'v2/Cargo.lock',
                'v2/src-tauri/resources/scrcpy-server-v3.1',
                'v2/src/lib/app-files-catalog.json', 'v2/src/lib/sideload-catalog.json',
                'v2/catalogs/cleanyourtv/catalog.json',
                'v2/mobile/scripts/release-evidence.py',
                '.github/actions/android-release-toolchain/action.yml',
            ]:
                with self.subTest(event=event, source=source):
                    self.assertTrue(any(fnmatch.fnmatchcase(source, pattern) for pattern in patterns))
            self.assertFalse(any(fnmatch.fnmatchcase('v2/telemetry-worker/src/index.ts', p) for p in patterns))
        smoke = workflow.split('  smoke:\n', 1)[1].split('  release:\n', 1)[0]
        release = workflow.split('  release:\n', 1)[1]
        self.assertIn("github.ref == 'refs/heads/main'", smoke)
        for job in [smoke, release]:
            self.assertIn(':tauri-plugin-atv-adb:testDebugUnitTest', job)
            self.assertIn('release-evidence.py junit', job)
        self.assertIn('UPLOAD_OUTCOME: ${{ steps.upload.outcome }}', release)
        self.assertIn('release-evidence.py publish', release)

    def test_whats_new_is_required_for_tags_before_any_credential(self):
        root = Path(__file__).resolve().parents[3]
        workflow = (root / '.github/workflows/mobile-play-release.yml').read_text()
        release = workflow.split('  release:\n', 1)[1].split('\n  notes:\n', 1)[0]
        resolve = release.split('      - name: Resolve version\n', 1)[1].split('      - name:', 1)[0]
        self.assertIn('args+=(--tag "$GITHUB_REF_NAME" --notes required)', resolve)
        self.assertIn('args+=(--notes optional)', resolve)
        self.assertIn('echo "notes=$(jq -r \'.notes_file // ""\' "$RUNNER_TEMP/version.json")"', resolve)
        position = release.index('      - name: Resolve version\n')
        for later in ['secrets.', 'uses: ./.github/actions/android-release-toolchain', 'scripts/build-play-release.py']:
            with self.subTest(later=later):
                self.assertLess(position, release.index(later))
        upload = release.split('      - name: Upload to Google Play\n', 1)[1].split('      - name:', 1)[0]
        self.assertIn('NOTES_FILE: ${{ steps.version.outputs.notes }}', upload)
        self.assertIn('notes=(--notes-file "$NOTES_FILE")', upload)
        self.assertIn('"${notes[@]}" | tee "$RUNNER_TEMP/publish.json"', upload)
        self.assertIn("(inputs.mode == 'build' || inputs.mode == 'publish')", release)

    def test_notes_mode_sets_whats_new_without_building(self):
        root = Path(__file__).resolve().parents[3]
        workflow = (root / '.github/workflows/mobile-play-release.yml').read_text()
        self.assertIn('options: [build, publish, smoke, notes, notes-dry-run, promote, promote-dry-run, '
                      'rollout, rollout-dry-run]', workflow)
        notes = workflow.split('\n  notes:\n', 1)[1].split('\n  production:\n', 1)[0]
        self.assertIn("if: github.event_name == 'workflow_dispatch' && "
                      "(inputs.mode == 'notes' || inputs.mode == 'notes-dry-run')", notes)
        self.assertIn('environment: google-play', notes)
        self.assertIn('git merge-base --is-ancestor HEAD FETCH_HEAD', notes)
        self.assertIn('play-publish.py notes-check', notes)
        self.assertIn('play-publish.py notes --service-account', notes)
        self.assertIn("DRY_RUN: ${{ inputs.mode == 'notes-dry-run' }}", notes)
        self.assertIn('if [[ "$DRY_RUN" == true ]]; then args+=(--dry-run); fi', notes)
        for absent in ['build-play-release.py', 'play-publish.py upload', 'KEYSTORE']:
            with self.subTest(absent=absent):
                self.assertNotIn(absent, notes)
        smoke = workflow.split('  smoke:\n', 1)[1].split('  release:\n', 1)[0]
        self.assertNotIn('notes', smoke.split('    steps:', 1)[0])

    def test_production_only_promotes_a_tested_build_from_main(self):
        root = Path(__file__).resolve().parents[3]
        workflow = (root / '.github/workflows/mobile-play-release.yml').read_text()
        production = workflow.split('\n  production:\n', 1)[1]
        self.assertIn("(inputs.mode == 'promote' || inputs.mode == 'promote-dry-run' ||\n"
                      "       inputs.mode == 'rollout' || inputs.mode == 'rollout-dry-run')", production)
        self.assertIn('environment: google-play', production)
        self.assertIn('persist-credentials: false', production)
        self.assertIn('git merge-base --is-ancestor HEAD FETCH_HEAD', production)
        self.assertIn('args=(promote --rollout "${ROLLOUT:-100}")', production)
        self.assertIn('if [[ "$COMMAND" == rollout && -z "$ROLLOUT" ]]; then', production)
        rollout_input = workflow.split('      rollout:\n', 1)[1].split('      cancel_review:\n', 1)[0]
        self.assertIn("default: ''", rollout_input)
        self.assertIn('args=(rollout "$ROLLOUT")', production)
        self.assertIn("DRY_RUN: ${{ endsWith(inputs.mode, '-dry-run') }}", production)
        for absent in ['build-play-release.py', 'play-publish.py upload', 'KEYSTORE', 'android-release-toolchain']:
            with self.subTest(absent=absent):
                self.assertNotIn(absent, production)
        release = workflow.split('  release:\n', 1)[1].split('\n  notes:\n', 1)[0]
        self.assertIn('if [[ "$track" == production || "$track" == *:production ]]; then', release)
        self.assertIn("(inputs.mode == 'build' || inputs.mode == 'publish')", release)

    def test_a_review_in_progress_is_cancelled_only_on_request(self):
        root = Path(__file__).resolve().parents[3]
        workflow = (root / '.github/workflows/mobile-play-release.yml').read_text()
        cancel_input = workflow.split('      cancel_review:\n', 1)[1].split('\n\n', 1)[0]
        self.assertIn('type: boolean', cancel_input)
        self.assertIn('default: false', cancel_input)
        release = workflow.split('  release:\n', 1)[1].split('\n  notes:\n', 1)[0]
        self.assertIn("CANCEL_REVIEW: ${{ github.event_name == 'workflow_dispatch' && inputs.cancel_review }}", release)
        self.assertIn('if [[ "$CANCEL_REVIEW" == true ]]; then notes+=(--cancel-review); fi', release)
        notes = workflow.split('\n  notes:\n', 1)[1].split('\n  production:\n', 1)[0]
        self.assertIn('if [[ "$CANCEL_REVIEW" == true && "$DRY_RUN" != true ]]; then args+=(--cancel-review); fi', notes)
        production = workflow.split('\n  production:\n', 1)[1]
        self.assertNotIn('cancel', production.lower())

    def test_whats_new_files_are_checked_in_preflight_and_skip_the_smoke_build(self):
        root = Path(__file__).resolve().parents[3]
        preflight = (root / '.github/workflows/mobile-release-preflight.yml').read_text()
        self.assertEqual(preflight.count("'v2/mobile/store-listing/whats-new/**'"), 2)
        self.assertIn('play-publish.py notes-check', preflight)
        workflow = (root / '.github/workflows/mobile-play-release.yml').read_text()
        self.assertEqual(workflow.count("      - 'v2/mobile/**'\n      - '!v2/mobile/store-listing/whats-new/**'\n"), 2)

    def test_mobile_internal_reaches_internal_testing_only(self):
        root = Path(__file__).resolve().parents[3]
        workflow = (root / '.github/workflows/mobile-play-release.yml').read_text()
        self.assertIn('    branches: [main, mobile-internal]\n', workflow)
        smoke = workflow.split('  smoke:\n', 1)[1].split('  release:\n', 1)[0]
        release = workflow.split('  release:\n', 1)[1]
        self.assertNotIn('refs/heads/mobile-internal', smoke)
        self.assertIn("(github.event_name == 'push' && github.ref == 'refs/heads/mobile-internal')", release)
        self.assertIn("TRACK: ${{ github.ref == 'refs/heads/mobile-internal' && 'internal' || "
                      "(github.event_name == 'push' && 'internal,alpha' || inputs.track) }}", release)
        self.assertIn("|| (github.ref == 'refs/heads/mobile-internal' && 'mobile-internal') || 'release' }}", workflow)
        self.assertIn('--newer-than-testers', release)
        self.assertIn('git merge-base --is-ancestor HEAD FETCH_HEAD', release)
        self.assertIn('play-publish.py next-code', release)
        self.assertIn('--version-name "${{ steps.play.outputs.name }}"', release)


if __name__ == '__main__':
    unittest.main()
