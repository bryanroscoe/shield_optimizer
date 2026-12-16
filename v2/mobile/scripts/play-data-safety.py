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
REQUIREMENTS = {'OPTIONAL', 'REQUIRED', 'MULTIPLE_CHOICE', 'SINGLE_CHOICE', 'MAYBE_REQUIRED'}
TEXT_QUESTIONS = {'PSL_ACM_SPECIFY', 'PSL_ACCOUNT_DELETION_URL', 'PSL_DATA_DELETION_URL',
                  'PSL_OUTSIDE_APP_ACCOUNT_TYPE_SPECIFY'}
URL_QUESTIONS = {'PSL_ACCOUNT_DELETION_URL', 'PSL_DATA_DELETION_URL'}
COLLECTS = 'PSL_DATA_COLLECTION_COLLECTS_PERSONAL_DATA'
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


def load_play():
    spec = importlib.util.spec_from_file_location('play_publish', Path(__file__).with_name('play-publish.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class Answers:
    def __init__(self, text):
        self.text = text
        rows = list(csv.reader(io.StringIO(text)))
        self.header = rows[0] if rows else []
        self.rows = [row for row in rows[1:] if row]

    def value(self, question, response=''):
        for row in self.rows:
            if row[0] == question and row[1] == response:
                return row[2].strip()
        return None

    def true(self, question, response=''):
        return (self.value(question, response) or '').lower() == 'true'

    def chosen(self, question):
        return [row for row in self.rows if row[0] == question and row[2].strip().lower() == 'true']

    def data_types(self):
        """(response id, label) of every data type row, in the file's order."""
        return [(row[1], row[4]) for row in self.rows if row[0].startswith(TYPE_PREFIX)]

    def declared(self):
        return [(row[1], row[4]) for row in self.rows if row[0].startswith(TYPE_PREFIX)
                and row[2].strip().lower() == 'true']


def label_tail(label):
    return label.rsplit('/', 1)[-1].strip()


def check(answers):
    """Every problem that would send Play an inconsistent or malformed declaration."""
    if answers.header != HEADER:
        return [f'header must be: {",".join(HEADER)}']
    problems, seen = [], set()
    for number, row in enumerate(answers.rows, start=2):
        if len(row) != len(HEADER):
            problems.append(f'line {number}: {len(row)} columns, expected {len(HEADER)}')
            continue
        question, response, value, requirement, _ = row
        if (question, response) in seen:
            problems.append(f'line {number}: {question} {response} appears twice')
        seen.add((question, response))
        if requirement not in REQUIREMENTS:
            problems.append(f'line {number}: unknown answer requirement {requirement!r}')
        if question in TEXT_QUESTIONS:
            if question in URL_QUESTIONS and value and not value.startswith('https://'):
                problems.append(f'line {number}: {question} must be an https:// URL')
        elif value.strip().lower() not in ('', 'true', 'false'):
            problems.append(f'line {number}: {question} {response} must be true, false or empty, not {value!r}')
        if requirement == 'REQUIRED' and not value.strip():
            problems.append(f'line {number}: {question} is required')
    if problems:
        return problems
    for question in sorted({row[0] for row in answers.rows if row[3] == 'SINGLE_CHOICE'}):
        if len(answers.chosen(question)) > 1:
            problems.append(f'{question}: more than one choice is true')
    if len(answers.chosen('PSL_SUPPORT_DATA_DELETION_BY_USER')) != 1:
        problems.append('PSL_SUPPORT_DATA_DELETION_BY_USER: answer exactly one choice')
    accounts = answers.chosen('PSL_SUPPORTED_ACCOUNT_CREATION_METHODS')
    if not accounts:
        problems.append('PSL_SUPPORTED_ACCOUNT_CREATION_METHODS: answer at least one choice')
    elif answers.true('PSL_SUPPORTED_ACCOUNT_CREATION_METHODS', 'PSL_ACM_NONE') and len(accounts) > 1:
        problems.append('PSL_SUPPORTED_ACCOUNT_CREATION_METHODS: "no account" is combined with a method')
    known = {response for response, _ in answers.data_types()}
    declared = {response for response, _ in answers.declared()}
    if answers.true(COLLECTS) != bool(declared):
        problems.append(f'{COLLECTS} is {answers.value(COLLECTS)} but {len(declared)} data types are declared')
    for row in answers.rows:
        if not row[0].startswith(USAGE_PREFIX):
            continue
        parts = row[0].split(':')
        if len(parts) != 3 or parts[1] not in known:
            problems.append(f'{row[0]}: not a usage question of a known data type')
        elif parts[1] not in declared and row[2].strip():
            problems.append(f'{row[0]} {row[1]}: answered, but {parts[1]} is not declared')
    for data_type in sorted(declared):
        usage = f'{USAGE_PREFIX}{data_type}:'
        collected = answers.true(usage + SHARING, COLLECTED)
        shared = answers.true(usage + SHARING, SHARED)
        if not (collected or shared):
            problems.append(f'{data_type}: declared but neither collected nor shared')
        if collected and (answers.value(usage + EPHEMERAL) or '').lower() not in ('true', 'false'):
            problems.append(f'{data_type}: answer whether it is processed ephemerally')
        if len(answers.chosen(usage + CONTROL)) != 1:
            problems.append(f'{data_type}: answer whether it is required or optional')
        if collected != bool(answers.chosen(usage + COLLECTION_PURPOSE)):
            problems.append(f'{data_type}: collection purposes must be given exactly when it is collected')
        if shared != bool(answers.chosen(usage + SHARING_PURPOSE)):
            problems.append(f'{data_type}: sharing purposes must be given exactly when it is shared')
    return problems


def yes_no(answers, question, response=''):
    value = answers.value(question, response)
    return {'true': 'Yes', 'false': 'No'}.get((value or '').lower(), 'not answered')


def summary(answers):
    lines = [f'Collects or shares required user data: {yes_no(answers, COLLECTS)}',
             f'Encrypted in transit: {yes_no(answers, "PSL_DATA_COLLECTION_ENCRYPTED_IN_TRANSIT")}']
    accounts = [label_tail(row[4]) for row in answers.chosen('PSL_SUPPORTED_ACCOUNT_CREATION_METHODS')]
    lines.append(f'Account creation: {"; ".join(accounts) or "not answered"}')
    lines.append(f'Log in with accounts made outside the app: {yes_no(answers, "PSL_HAS_OUTSIDE_APP_ACCOUNTS")}')
    deletion = [label_tail(row[4]) for row in answers.chosen('PSL_SUPPORT_DATA_DELETION_BY_USER')]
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
        ephemeral = (answers.value(usage + EPHEMERAL) or '').lower()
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
    except OSError as error:
        print(f'Cannot read {args.csv}: {error}', file=sys.stderr)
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
    try:
        client = play_publish.Play.from_file(args.service_account, package=args.package or play_publish.PACKAGE)
        result = submit(client, text)
    except (play_publish.PlayError, OSError, ValueError, subprocess.SubprocessError) as error:
        print(f'Play Data safety update failed: {error}', file=sys.stderr)
        return 1
    print(f'Play accepted the Data safety declaration for {client.package}: {result or "{}"}')
    return 0


if __name__ == '__main__':
    sys.exit(main())
