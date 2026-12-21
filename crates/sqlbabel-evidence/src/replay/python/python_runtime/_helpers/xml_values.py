"""Snowflake XML elements, represented by their JSON content and child positions."""

from __future__ import annotations

import json
import re
from decimal import Decimal
from typing import Any
from xml.parsers import expat
from xml.sax.saxutils import escape

from sqlbabel.python_runtime.constants import DECIMAL_POINT, EXPONENT_MARK, XML_BOOLEANS
from sqlbabel.python_runtime.exceptions import XmlError


def _atom(*, text: str, literal: bool) -> Any:
    if literal:
        return text
    if text in XML_BOOLEANS:
        return XML_BOOLEANS[text]
    if re.fullmatch(r"-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?", text):
        if EXPONENT_MARK in text.upper():
            return float(text)
        if DECIMAL_POINT in text:
            return Decimal(text)
        return int(text)
    return text


def _written(*, value: Any, markup: bool = False) -> str:
    if isinstance(value, dict):
        entries: list[str] = [
            f"{_written(value=k)}:{_written(value=value[k], markup=markup)}" for k in sorted(value)
        ]
        return "{" + ",".join(entries) + "}"
    if isinstance(value, list):
        return "[" + ",".join(_written(value=item, markup=markup) for item in value) + "]"
    if isinstance(value, Decimal):
        if markup:
            return format(value, "f")
        whole, _, fraction = format(value, "f").partition(DECIMAL_POINT)
        return (whole + DECIMAL_POINT + fraction.rstrip("0")).rstrip(DECIMAL_POINT)
    if isinstance(value, float):
        return format(value, ".15e")
    return json.dumps(value, ensure_ascii=False)


class _Document:
    def __init__(self, literal: bool) -> None:
        self.literal = literal
        self.stack: list[tuple[dict[str, Any], list[Any]]] = []
        self.space: list[str] = ["default"]
        self.root: dict[str, Any] | None = None

    def start(self, *event: Any) -> None:
        tag, attrs = event
        self.space.append(attrs.pop("xml:space", self.space[-1]))
        element: dict[str, Any] = {
            "@" + key: _atom(text=value, literal=self.literal) for key, value in attrs.items()
        }
        element["@"] = tag
        self.stack.append((element, []))

    def text(self, data: str) -> None:
        children: list[Any] = self.stack[-1][1]
        if children and isinstance(children[-1], str):
            children[-1] += data
        else:
            children.append(data)

    def end(self, tag: str) -> None:
        element, children = self.stack.pop()
        preserve: bool = self.space.pop() == "preserve"
        content: list[Any] = []
        for child in children:
            if isinstance(child, str):
                text: str = child if preserve else child.strip()
                if text:
                    content.append(_atom(text=text, literal=self.literal))
                continue
            name: str = child["@"]
            position: int = len(content)
            if name not in element:
                element[name] = position
            elif isinstance(element[name], list):
                element[name].append(position)
            else:
                element[name] = [element[name], position]
            content.append(child)
        element["$"] = content if len(content) > 1 else content[0] if content else ""
        if self.stack:
            self.stack[-1][1].append(element)
        else:
            self.root = element


def _element(*, document: str, literal: bool) -> dict[str, Any] | None:
    if not document.strip():
        return None
    parser: Any = expat.ParserCreate()
    tree: _Document = _Document(literal)
    document = re.sub(
        r"<!\[CDATA\[.*?\]\]>|<!--.*?-->|&(?=\s)",
        lambda match: match[0].replace("&", "&amp;") if len(match[0]) == 1 else match[0],
        document,
        flags=re.S,
    )

    def refuse_doctype(*args: Any) -> None:
        raise XmlError("unsupported XML document type")

    parser.StartDoctypeDeclHandler = refuse_doctype
    parser.StartElementHandler = tree.start
    parser.EndElementHandler = tree.end
    parser.CharacterDataHandler = tree.text
    try:
        parser.Parse(document, True)
    except expat.ExpatError as error:
        if error.code == expat.errors.codes[expat.errors.XML_ERROR_JUNK_AFTER_DOC_ELEMENT]:
            raise XmlError("more than one document in the input") from error
        if not tree.stack:
            raise XmlError("not an XML element, pos 1") from error
        position: int = len(document.encode()[: parser.ErrorByteIndex].decode())
        closing: re.Match[str] | None = re.match(r"([^<>\s]+)\s*>", document[position:])
        if closing:
            position += closing.end()
            if all(item["@"] != closing[1] for item, _ in tree.stack):
                raise XmlError(f"no opening tag for </{closing[1]}>, pos {position}") from error
        raise XmlError(
            f"missing closing tags: </{tree.stack[-1][0]['@']}>, pos {position}"
        ) from error
    return tree.root


def check_xml(document: str) -> str | None:
    try:
        _element(document=document, literal=True)
    except XmlError as error:
        return str(error)
    return None


def parse_xml(*, document: str, literal: bool) -> str | None:
    try:
        element: dict[str, Any] | None = _element(document=document, literal=literal)
    except XmlError as error:
        raise XmlError(f"100100: Error parsing XML: {error}") from error
    return _written(value=element, markup=True) if element is not None else None


def _number(text: str) -> Decimal | float:
    return float(text) if EXPONENT_MARK in text.upper() else Decimal(text)


def xml_json(document: str) -> str:
    return _written(value=json.loads(document, parse_float=_number))


def xml_get(*, document: str, tag: str, instance: int) -> str | None:
    element: dict[str, Any] = json.loads(document, parse_float=_number)
    content: Any = element["$"]
    children: list[Any] = content if isinstance(content, list) else [content]
    for child in children:
        if isinstance(child, dict) and child.get("@") == tag:
            if instance == 0:
                return _written(value=child, markup=True)
            instance -= 1
    return None


def _content(value: Any) -> str:
    return value if isinstance(value, str) else _written(value=value, markup=True)


def _attribute(value: Any) -> str:
    return escape(
        _content(value), {'"': "&quot;", "'": "&apos;", "\n": "&#10;", "\r": "&#13;", "\t": "&#9;"}
    )


def _markup(value: Any) -> str:
    if isinstance(value, list):
        return "".join(_markup(child) for child in value)
    if not isinstance(value, dict):
        return escape(_content(value))
    tag: str = value["@"]
    attributes: str = "".join(
        f' {key[1:]}="{_attribute(item)}"'
        for key, item in value.items()
        if key.startswith("@") and len(key) > 1
    )
    parts: list[Any] = value["$"] if isinstance(value["$"], list) else [value["$"]]
    if any(isinstance(part, str) and part.strip() != part for part in parts):
        attributes += ' xml:space="preserve"'
    return f"<{tag}{attributes}>{_markup(value['$'])}</{tag}>"


def xml_text(document: str) -> str:
    return _markup(json.loads(document, parse_float=_number))


def _typed_tag(*, tag: str, value: Any) -> str:
    if not re.fullmatch(r"[A-Za-z_][A-Za-z_0-9.-]*", tag):
        raise XmlError("TO_XML requires simple XML element names")
    # Snowflake reserves _. for escaped name characters, including the dot itself.
    tag = tag.replace("_.", "__.2E.")
    if value is None:
        return f'<{tag} type="NULL_VALUE" xsi:nil="true"/>'
    kind: str
    content: str
    space: str = ""
    if isinstance(value, dict):
        kind = "OBJECT"
        content = "".join(_typed_tag(tag=k, value=value[k]) for k in sorted(value))
    elif isinstance(value, list):
        kind = "ARRAY"
        content = "".join(_typed_tag(tag="e", value=item) for item in value)
    elif isinstance(value, str):
        kind = "VARCHAR"
        if value.strip() != value:
            space = ' xml:space="preserve"'
        content = re.sub(r"[\x00-\x08\x0b-\x1f]", lambda char: f"&#{ord(char[0])};", escape(value))
    elif isinstance(value, bool):
        kind = "BOOLEAN"
        content = json.dumps(value)
    elif isinstance(value, int):
        kind = "INTEGER"
        content = str(value)
    else:
        raise XmlError("TO_XML requires integral JSON numbers")
    return f'<{tag} type="{kind}"{space}>{content}</{tag}>'


def xml_generate(document: str) -> str:
    return _typed_tag(tag="SnowflakeData", value=json.loads(document))
