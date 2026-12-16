#!/usr/bin/env python3
"""Check Google Play's Data safety declaration in v2/mobile/store-listing/data-safety.csv and send it.

The file is Play Console's own CSV format (App content > Data safety > Export to CSV): one row
per answer, with the question and response ids, the value, the answer requirement and a label.
`POST applications/<package>/dataSafety` replaces the whole declaration with it, so the file
holds every answer, not just the ones that change.

Default: check the file and print every answer it gives; nothing is sent.
--apply: also send it to Play (needs --service-account).

Standard library only; authentication is play-publish.py's. Credentials are read from the file
and never printed.
"""
import argparse
import csv
import importlib.util
import io
from pathlib import Path
import subprocess
import sys

MOBILE_DIR = Path(__file__).resolve().parents[1]
CSV_PATH = MOBILE_DIR / 'store-listing' / 'data-safety.csv'
HEADER = ['Question ID (machine readable)', 'Response ID (machine readable)', 'Response value',
          'Answer requirement', 'Human-friendly question label']
COLLECTS = 'PSL_DATA_COLLECTION_COLLECTS_PERSONAL_DATA'
ENCRYPTED = 'PSL_DATA_COLLECTION_ENCRYPTED_IN_TRANSIT'
ACCOUNTS = 'PSL_SUPPORTED_ACCOUNT_CREATION_METHODS'
NO_ACCOUNTS = 'PSL_ACM_NONE'
DELETION = 'PSL_SUPPORT_DATA_DELETION_BY_USER'
OUTSIDE = 'PSL_HAS_OUTSIDE_APP_ACCOUNTS'
OUTSIDE_TYPES = 'PSL_OUTSIDE_APP_ACCOUNT_TYPES'
TYPE_PREFIX = 'PSL_DATA_TYPES_'
USAGE_PREFIX = 'PSL_DATA_USAGE_RESPONSES:'
SHARING = 'PSL_DATA_USAGE_COLLECTION_AND_SHARING'
COLLECTED = 'PSL_DATA_USAGE_ONLY_COLLECTED'
SHARED = 'PSL_DATA_USAGE_ONLY_SHARED'
EPHEMERAL = 'PSL_DATA_USAGE_EPHEMERAL'
CONTROL = 'DATA_USAGE_USER_CONTROL'
OPTIONAL_CONTROL = 'PSL_DATA_USAGE_USER_CONTROL_OPTIONAL'
COLLECTION_PURPOSE = 'DATA_USAGE_COLLECTION_PURPOSE'
SHARING_PURPOSE = 'DATA_USAGE_SHARING_PURPOSE'

# Every question and response id of the form, with its answer requirement, as Play Console
# exported it in 2026 (the export's order). A row outside this list is a typo or a form change:
# take the new ids from a fresh Play Console export, never invent them.
TOP_LEVEL = [
    (COLLECTS, 'REQUIRED', ['']),
    (ENCRYPTED, 'MAYBE_REQUIRED', ['']),
    (ACCOUNTS, 'MULTIPLE_CHOICE', ['PSL_ACM_USER_ID_PASSWORD', 'PSL_ACM_USER_ID_OTHER_AUTH',
                                   'PSL_ACM_USER_ID_PASSWORD_OTHER_AUTH', 'PSL_ACM_OAUTH', 'PSL_ACM_OTHER',
                                   NO_ACCOUNTS]),
    ('PSL_ACM_SPECIFY', 'MAYBE_REQUIRED', ['']),
    ('PSL_ACCOUNT_DELETION_URL', 'MAYBE_REQUIRED', ['']),
    (DELETION, 'SINGLE_CHOICE', ['DATA_DELETION_YES', 'DATA_DELETION_NO', 'DATA_DELETION_NO_AUTO_DELETED']),
    ('PSL_DATA_DELETION_URL', 'MAYBE_REQUIRED', ['']),
    ('PSL_DATA_COLLECTION_COMPLIES_FAMILY_POLICY', 'OPTIONAL', ['']),
    ('PSL_INDEPENDENTLY_VALIDATED', 'OPTIONAL', ['']),
    ('PSL_UPI_BADGE_OPT_IN', 'OPTIONAL', ['']),
    (OUTSIDE, 'OPTIONAL', ['']),
    (OUTSIDE_TYPES, 'MULTIPLE_CHOICE', ['PSL_LOGIN_WITH_OUTSIDE_APP_ID',
                                        'PSL_LOGIN_THROUGH_EMPLOYMENT_OR_ENTERPRISE_ACCOUNT',
                                        'PSL_OUTSIDE_APP_ACCOUNT_TYPE_OTHER']),
    ('PSL_OUTSIDE_APP_ACCOUNT_TYPE_SPECIFY', 'MAYBE_REQUIRED', ['']),
]
DATA_TYPES = [
    ('PSL_DATA_TYPES_PERSONAL', ['PSL_NAME', 'PSL_EMAIL', 'PSL_USER_ACCOUNT', 'PSL_ADDRESS', 'PSL_PHONE',
                                 'PSL_RACE_ETHNICITY', 'PSL_POLITICAL_RELIGIOUS',
                                 'PSL_SEXUAL_ORIENTATION_GENDER_IDENTITY', 'PSL_OTHER_PERSONAL']),
    ('PSL_DATA_TYPES_FINANCIAL', ['PSL_CREDIT_DEBIT_BANK_ACCOUNT_NUMBER', 'PSL_PURCHASE_HISTORY',
                                  'PSL_CREDIT_SCORE', 'PSL_OTHER']),
    ('PSL_DATA_TYPES_LOCATION', ['PSL_APPROX_LOCATION', 'PSL_PRECISE_LOCATION']),
    ('PSL_DATA_TYPES_SEARCH_AND_BROWSING', ['PSL_WEB_BROWSING_HISTORY']),
    ('PSL_DATA_TYPES_EMAIL_AND_TEXT', ['PSL_EMAILS', 'PSL_SMS_CALL_LOG', 'PSL_OTHER_MESSAGES']),
    ('PSL_DATA_TYPES_PHOTOS_AND_VIDEOS', ['PSL_PHOTOS', 'PSL_VIDEOS']),
    ('PSL_DATA_TYPES_AUDIO', ['PSL_AUDIO', 'PSL_MUSIC', 'PSL_OTHER_AUDIO']),
    ('PSL_DATA_TYPES_HEALTH_AND_FITNESS', ['PSL_HEALTH', 'PSL_FITNESS']),
    ('PSL_DATA_TYPES_CONTACTS', ['PSL_CONTACTS']),
    ('PSL_DATA_TYPES_CALENDAR', ['PSL_CALENDAR']),
    ('PSL_DATA_TYPES_APP_PERFORMANCE', ['PSL_CRASH_LOGS', 'PSL_PERFORMANCE_DIAGNOSTICS', 'PSL_OTHER_PERFORMANCE']),
    ('PSL_DATA_TYPES_FILES_AND_DOCS', ['PSL_FILES_AND_DOCS']),
    ('PSL_DATA_TYPES_APP_ACTIVITY', ['PSL_USER_INTERACTION', 'PSL_IN_APP_SEARCH_HISTORY', 'PSL_APPS_ON_DEVICE',
                                     'PSL_USER_GENERATED_CONTENT', 'PSL_OTHER_APP_ACTIVITY']),
    ('PSL_DATA_TYPES_IDENTIFIERS', ['PSL_DEVICE_ID']),
]
PURPOSES = ['PSL_APP_FUNCTIONALITY', 'PSL_ANALYTICS', 'PSL_DEVELOPER_COMMUNICATIONS',
            'PSL_FRAUD_PREVENTION_SECURITY', 'PSL_ADVERTISING', 'PSL_PERSONALIZATION', 'PSL_ACCOUNT_MANAGEMENT']
USAGE = [
    (SHARING, 'MULTIPLE_CHOICE', [COLLECTED, SHARED]),
    (EPHEMERAL, 'MAYBE_REQUIRED', ['']),
    (CONTROL, 'SINGLE_CHOICE', [OPTIONAL_CONTROL, 'PSL_DATA_USAGE_USER_CONTROL_REQUIRED']),
    (COLLECTION_PURPOSE, 'MULTIPLE_CHOICE', PURPOSES),
    (SHARING_PURPOSE, 'MULTIPLE_CHOICE', PURPOSES),
]
TEXT_QUESTIONS = {'PSL_ACM_SPECIFY', 'PSL_ACCOUNT_DELETION_URL', 'PSL_DATA_DELETION_URL',
                  'PSL_OUTSIDE_APP_ACCOUNT_TYPE_SPECIFY'}
URL_QUESTIONS = {'PSL_ACCOUNT_DELETION_URL', 'PSL_DATA_DELETION_URL'}


def form():
    """(question, response) -> answer requirement for every row of the form, in export order."""
    rows = {}
    for question, requirement, responses in TOP_LEVEL:
        rows.update({(question, response): requirement for response in responses})
    for category, data_types in DATA_TYPES:
        rows.update({(category, data_type): 'MULTIPLE_CHOICE' for data_type in data_types})
    for _, data_types in DATA_TYPES:
        for data_type in data_types:
            for question, requirement, responses in USAGE:
                rows.update({(f'{USAGE_PREFIX}{data_type}:{question}', response): requirement
                             for response in responses})
    return rows


def load_play():
    spec = importlib.util.spec_from_file_location('play_publish', Path(__file__).with_name('play-publish.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class Answers:
    def __init__(self, text):
        self.text = text
        reader = csv.reader(io.StringIO(text))
        self.header = next(reader, [])
        # (file line, row); blank lines are skipped but keep the numbering of the rest.
        self.numbered = [(reader.line_num, row) for row in reader if row]
        self.rows = [row for _, row in self.numbered]

    def value(self, question, response=''):
        for row in self.rows:
            if row[0] == question and row[1] == response and len(row) > 2:
                return row[2]
        return None

    def true(self, question, response=''):
        return self.value(question, response) == 'true'

    def chosen(self, question):
        return [row for row in self.rows if row[0] == question and len(row) > 2 and row[2] == 'true']

    def data_types(self):
        """(response id, label) of every data type row, in the file's order."""
        return [(row[1], row[4]) for row in self.rows if row[0].startswith(TYPE_PREFIX) and len(row) > 4]

    def declared(self):
        return [(row[1], row[4]) for row in self.rows if row[0].startswith(TYPE_PREFIX)
                and len(row) > 4 and row[2] == 'true']


def label_tail(label):
    return label.rsplit('/', 1)[-1].strip()


def check(answers):
    """Every problem that would send Play an inconsistent or malformed declaration."""
    if answers.header != HEADER:
        return [f'header must be: {",".join(HEADER)}']
    expected = form()
    problems, seen = [], set()
    for number, row in answers.numbered:
        if len(row) != len(HEADER):
            problems.append(f'line {number}: {len(row)} columns, expected {len(HEADER)}')
            continue
        question, response, value, requirement, _ = row
        key = (question, response)
        if key in seen:
            problems.append(f'line {number}: {question} {response} appears twice')
        seen.add(key)
        if key not in expected:
            problems.append(f'line {number}: {question} {response} is not a question of the Data safety form')
        elif requirement != expected[key]:
            problems.append(f'line {number}: {question} {response} has requirement {requirement}, '
                            f'Play exports {expected[key]}')
        if question in TEXT_QUESTIONS:
            if value != value.strip():
                problems.append(f'line {number}: {question} has leading or trailing spaces')
            if question in URL_QUESTIONS and value and not value.startswith('https://'):
                problems.append(f'line {number}: {question} must be an https:// URL')
        elif value not in ('', 'true', 'false'):
            problems.append(f'line {number}: {question} {response} must be true, false or empty, not {value!r}')
        if requirement == 'REQUIRED' and not value:
            problems.append(f'line {number}: {question} is required')
    missing = [key for key in expected if key not in seen]
    if missing:
        problems.append(f'{len(missing)} rows of the form are missing, first {missing[0][0]} {missing[0][1]}')
    if problems:
        return problems

    for question in sorted({row[0] for row in answers.rows if row[3] == 'SINGLE_CHOICE'}):
        if len(answers.chosen(question)) > 1:
            problems.append(f'{question}: more than one choice is true')
    if len(answers.chosen(DELETION)) != 1:
        problems.append(f'{DELETION}: answer exactly one choice')
    accounts = [row[1] for row in answers.chosen(ACCOUNTS)]
    if not accounts:
        problems.append(f'{ACCOUNTS}: answer at least one choice')
    elif NO_ACCOUNTS in accounts and len(accounts) > 1:
        problems.append(f'{ACCOUNTS}: "no account" is combined with a method')
    elif NO_ACCOUNTS not in accounts and not answers.value('PSL_ACCOUNT_DELETION_URL'):
        problems.append('PSL_ACCOUNT_DELETION_URL: an app with accounts must give one')
    if 'PSL_ACM_OTHER' in accounts and not answers.value('PSL_ACM_SPECIFY'):
        problems.append('PSL_ACM_SPECIFY: describe the "Other" account creation method')
    outside_types = [row[1] for row in answers.chosen(OUTSIDE_TYPES)]
    if answers.true(OUTSIDE) != bool(outside_types):
        problems.append(f'{OUTSIDE_TYPES}: choose how outside accounts are created exactly when {OUTSIDE} is true')
    if 'PSL_OUTSIDE_APP_ACCOUNT_TYPE_OTHER' in outside_types and not answers.value('PSL_OUTSIDE_APP_ACCOUNT_TYPE_SPECIFY'):
        problems.append('PSL_OUTSIDE_APP_ACCOUNT_TYPE_SPECIFY: describe the "Other" outside account type')

    declared = {response for response, _ in answers.declared()}
    if answers.true(COLLECTS) != bool(declared):
        problems.append(f'{COLLECTS} is {answers.value(COLLECTS) or "empty"} but {len(declared)} data types '
                        'are declared')
    if declared and answers.value(ENCRYPTED) not in ('true', 'false'):
        problems.append(f'{ENCRYPTED}: answer it when data is collected or shared')
    for row in answers.rows:
        if row[0].startswith(USAGE_PREFIX) and row[0].split(':')[1] not in declared and row[2]:
            problems.append(f'{row[0]} {row[1]}: answered, but {row[0].split(":")[1]} is not declared')
    for data_type in sorted(declared):
        usage = f'{USAGE_PREFIX}{data_type}:'
        collected = answers.true(usage + SHARING, COLLECTED)
        shared = answers.true(usage + SHARING, SHARED)
        if not (collected or shared):
            problems.append(f'{data_type}: declared but neither collected nor shared')
        if collected and answers.value(usage + EPHEMERAL) not in ('true', 'false'):
            problems.append(f'{data_type}: answer whether it is processed ephemerally')
        if len(answers.chosen(usage + CONTROL)) != 1:
            problems.append(f'{data_type}: answer whether it is required or optional')
        if collected != bool(answers.chosen(usage + COLLECTION_PURPOSE)):
            problems.append(f'{data_type}: collection purposes must be given exactly when it is collected')
        if shared != bool(answers.chosen(usage + SHARING_PURPOSE)):
            problems.append(f'{data_type}: sharing purposes must be given exactly when it is shared')
    return problems


def yes_no(answers, question, response=''):
    return {'true': 'Yes', 'false': 'No'}.get(answers.value(question, response), 'not answered')


def summary(answers):
    lines = [f'Collects or shares required user data: {yes_no(answers, COLLECTS)}',
             f'Encrypted in transit: {yes_no(answers, ENCRYPTED)}']
    accounts = [label_tail(row[4]) for row in answers.chosen(ACCOUNTS)]
    lines.append(f'Account creation: {"; ".join(accounts) or "not answered"}')
    lines.append(f'Log in with accounts made outside the app: {yes_no(answers, OUTSIDE)}')
    deletion = [label_tail(row[4]) for row in answers.chosen(DELETION)]
    lines.append(f'Users can request deletion: {"; ".join(deletion) or "not answered"}')
    for question, name in [('PSL_DATA_DELETION_URL', 'Delete data URL'),
                           ('PSL_ACCOUNT_DELETION_URL', 'Delete account URL')]:
        if answers.value(question):
            lines.append(f'{name}: {answers.value(question)}')
    declared = answers.declared()
    lines.append(f'Data types declared ({len(declared)}):')
    for data_type, label in declared:
        usage = f'{USAGE_PREFIX}{data_type}:'
        handling = ['collected' if answers.true(usage + SHARING, COLLECTED) else 'not collected',
                    'shared' if answers.true(usage + SHARING, SHARED) else 'not shared']
        ephemeral = answers.value(usage + EPHEMERAL)
        if ephemeral:
            handling.append('processed ephemerally' if ephemeral == 'true' else 'not ephemeral')
        control = answers.chosen(usage + CONTROL)
        if control:
            handling.append('optional' if control[0][1] == OPTIONAL_CONTROL else 'required')
        line = f'  {label.replace("/", " > ")}: {", ".join(handling)}'
        for question, name in [(COLLECTION_PURPOSE, 'collected for'), (SHARING_PURPOSE, 'shared for')]:
            purposes = [label_tail(row[4]) for row in answers.chosen(usage + question)]
            if purposes:
                line += f'; {name} {", ".join(purposes)}'
        lines.append(line)
    lines.append(f'Every other data type ({len(answers.data_types()) - len(declared)}): not declared')
    return lines


def submit(play, text):
    return play.call('POST', 'dataSafety', {'safetyLabels': text})


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--csv', type=Path, default=CSV_PATH)
    parser.add_argument('--apply', action='store_true', help='Send the declaration to Play (default: check only)')
    parser.add_argument('--service-account', type=Path, help='Play service-account JSON (needed with --apply)')
    parser.add_argument('--package', help='Default: com.atvoptimizer.mobile')
    args = parser.parse_args(argv)
    try:
        text = args.csv.read_text(encoding='utf-8-sig')
    except (OSError, ValueError) as error:
        print(f'Cannot read {args.csv}: {type(error).__name__}: {error}', file=sys.stderr)
        return 1
    answers = Answers(text)
    problems = check(answers)
    if problems:
        for problem in problems:
            print(f'{args.csv.name}: {problem}', file=sys.stderr)
        return 1
    print('\n'.join(summary(answers)))
    if not args.apply:
        print('Checked only; nothing was sent to Play (pass --apply to send it).')
        return 0
    if not args.service_account:
        print('--apply needs --service-account', file=sys.stderr)
        return 1
    play_publish = load_play()
    package = args.package or play_publish.PACKAGE
    try:
        client = play_publish.Play.from_file(args.service_account, package=package)
        result = submit(client, text)
    except (play_publish.PlayError, OSError, ValueError, subprocess.SubprocessError) as error:
        print(f'Play Data safety update failed: {error}', file=sys.stderr)
        return 1
    except (AttributeError, KeyError, TypeError) as error:
        # A malformed service-account file or token response; the message names no credential.
        print(f'Play Data safety update failed: unexpected {type(error).__name__}', file=sys.stderr)
        return 1
    print(f'Play accepted the Data safety declaration for {package}: {result or "{}"}')
    return 0


if __name__ == '__main__':
    sys.exit(main())
