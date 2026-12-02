"""The registry and lock text the dialect rules give, and the rules the dialect folders issue."""

from __future__ import annotations

import re
import subprocess
import tomllib
from pathlib import Path

from scripts.dialect_rule_codes.constants import (
    CODES_END,
    CONTINUATION_INDENT,
    DIALECTS,
    FIELD_INDENT,
    GENERATED_ENTRY,
    MAP_HEAD,
    RULE_CODE,
    RUSTFMT,
    SHARED_CODE,
    SHARED_DIRECTORY,
    TESTS_DIRECTORY,
    TESTS_MODULE,
    WIDTH,
)
from scripts.dialect_rule_codes.models import DialectRule


def read_rules(*, path: Path) -> tuple[DialectRule, ...]:
    """Every rule dialect_rules.toml defines, in its order."""
    with path.open("rb") as handle:
        table: dict[str, list[dict[str, str | list[str]]]] = tomllib.load(handle)
    return tuple(_rule(entry=entry) for entry in table["rules"])


def issued_rules(*, source: Path) -> dict[str, set[str]]:
    """The rule codes each dialect's folder issues outside its tests."""
    return {dialect: _codes(source=source / dialect, pattern=RULE_CODE) for dialect in DIALECTS}


def shared_text(*, source: Path) -> str:
    """The Rust text of the shared lineage checks outside their tests."""
    return "".join(path.read_text() for path in _sources(source=source / SHARED_DIRECTORY))


def message_problems(*, rules: tuple[DialectRule, ...], shared: set[str], text: str) -> list[str]:
    """Messages on a rule that is no shared rule, or that no shared check writes."""
    problems: list[str] = []
    for rule in rules:
        if rule.messages and rule.rule not in shared:
            problems.append(
                f"dialect_rules.toml limits {rule.rule}, which is no shared rule, by message"
            )
        problems.extend(
            f"dialect_rules.toml limits {rule.rule} to {message!r}, which no shared check writes"
            for message in rule.messages
            if message not in text
        )
    return problems


def shared_rules(*, source: Path) -> set[str]:
    """The rule codes the shared lineage checks issue outside their tests, for any dialect."""
    return _codes(source=source / SHARED_DIRECTORY, pattern=SHARED_CODE)


def rule_problems(
    *, rules: tuple[DialectRule, ...], issued: dict[str, set[str]], shared: set[str]
) -> list[str]:
    """Dialect rules issued with no entry, entries naming no dialect or shared rule, and repeats."""
    problems: list[str] = []
    defined: set[tuple[str, str]] = {(rule.dialect, rule.rule) for rule in rules}
    for dialect, codes in sorted(issued.items()):
        problems.extend(
            f"{dialect} issues {code}, which dialect_rules.toml does not define"
            for code in sorted(codes)
            if (dialect, code) not in defined
        )
    problems.extend(
        f"dialect_rules.toml defines {rule.rule} for {rule.dialect}, which issues no such rule"
        for rule in rules
        if rule.rule not in issued.get(rule.dialect, set()) | shared
    )
    keys: dict[str, list[str]] = {
        "rule": [f"{rule.rule} for {rule.dialect}" for rule in rules],
        "code": [rule.code for rule in rules],
        "name": [rule.name for rule in rules],
    }
    for field, values in keys.items():
        repeated: set[str] = {value for value in values if values.count(value) > 1}
        problems.extend(
            f"dialect_rules.toml repeats the {field} {value}" for value in sorted(repeated)
        )
    return problems


def registry_text(*, source: str, rules: tuple[DialectRule, ...]) -> str:
    """The registry `source` with the rules' entries ending CODES and their code map after it."""
    head: str = GENERATED_ENTRY.sub("", source.split(MAP_HEAD)[0]).rstrip("\n") + "\n"
    cut: int = head.index(CODES_END) + 1
    entries: str = "".join(_entry(rule=rule) for rule in rules)
    mapping: str = "".join(
        f'    DialectRuleCode {{ dialect: "{rule.dialect}", rule: "{rule.rule}", '
        f'messages: &[{_messages(rule=rule)}], code: "{rule.code}" }},\n'
        for rule in rules
    )
    text: str = head[:cut] + entries + head[cut:] + "\n" + MAP_HEAD + mapping + "];\n"
    formatted: subprocess.CompletedProcess[str] = subprocess.run(
        RUSTFMT, input=text, capture_output=True, text=True, check=True
    )
    return formatted.stdout


def lock_text(*, lock: str, rules: tuple[DialectRule, ...]) -> str:
    """The append-only lock with a line for each rule's code it does not list yet."""
    listed: set[str] = {line.strip() for line in lock.splitlines()}
    missing: list[str] = [
        f"{rule.code} {rule.name}" for rule in rules if f"{rule.code} {rule.name}" not in listed
    ]
    return lock + "".join(f"{line}\n" for line in missing)


def _entry(*, rule: DialectRule) -> str:
    """One CodeEntry for `rule`, its example a `check` command."""
    example: str = (
        f'echo "{_shell_quoted(text=rule.example)}" | sqlbabel check --dialect {rule.dialect}'
    )
    return (
        "    CodeEntry {\n"
        f'{FIELD_INDENT}code: "{rule.code}",\n'
        f'{FIELD_INDENT}name: "{rule.name}",\n'
        f"{FIELD_INDENT}alias: None,\n"
        f"{_field(name='title', text=rule.title)}"
        f"{FIELD_INDENT}help: Some({_literal(text=rule.help)}),\n"
        f"{_field(name='explanation', text=rule.explanation)}"
        f'{FIELD_INDENT}example: r#"{example}"#,\n'
        "    },\n"
    )


def _field(*, name: str, text: str) -> str:
    """`name: "text",` with the string continued over lines as it reaches the width."""
    lines: list[str] = [f'{FIELD_INDENT}{name}: "']
    for word in _literal(text=text)[1:-1].split(" "):
        line: str = lines[-1]
        if line.endswith('"') or len(line) + len(word) + len(' \\",') <= WIDTH:
            lines[-1] = line + ("" if line.endswith('"') else " ") + word
        else:
            lines[-1] = line + " \\"
            lines.append(CONTINUATION_INDENT + word)
    return "\n".join(lines) + '",\n'


def _literal(*, text: str) -> str:
    """`text` as a Rust string literal."""
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'


def _shell_quoted(*, text: str) -> str:
    """`text` as it reads inside double quotes in a POSIX shell."""
    for special in ("\\", '"', "$", "`"):
        text = text.replace(special, "\\" + special)
    return text


def _rule(*, entry: dict[str, str | list[str]]) -> DialectRule:
    """The rule one `[[rules]]` table defines."""
    text: dict[str, str] = {key: value for key, value in entry.items() if isinstance(value, str)}
    messages: str | list[str] = entry.get("messages", [])
    return DialectRule(**text, messages=tuple(messages) if isinstance(messages, list) else ())


def _messages(*, rule: DialectRule) -> str:
    """`rule`'s messages as the items of a Rust slice of string literals."""
    return ", ".join(_literal(text=message) for message in rule.messages)


def _sources(*, source: Path) -> list[Path]:
    """The Rust files under `source`, tests left out."""
    return [
        path
        for path in sorted(source.rglob("*.rs"))
        if TESTS_DIRECTORY not in path.relative_to(source).parts and path.name != TESTS_MODULE
    ]


def _codes(*, source: Path, pattern: re.Pattern[str]) -> set[str]:
    """The codes `pattern` finds in the Rust files under `source`, tests left out."""
    codes: set[str] = set()
    for path in _sources(source=source):
        codes.update(pattern.findall(path.read_text()))
    return codes
