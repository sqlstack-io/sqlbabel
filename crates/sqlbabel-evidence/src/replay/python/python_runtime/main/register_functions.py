"""`register_functions`: a conversion's project Python functions in a DuckDB connection."""

from __future__ import annotations

import hashlib
from collections.abc import Mapping, Sequence
from typing import Any

from sqlbabel.python_runtime._helpers.crossing import wrapped
from sqlbabel.python_runtime._helpers.xml_values import (
    check_xml,
    parse_xml,
    xml_generate,
    xml_get,
    xml_json,
    xml_text,
)
from sqlbabel.python_runtime.constants import (
    DIGEST_ABI,
    DOUBLE_TYPE,
    IMMUTABLE,
    PINNED_DUCKDB_VERSION,
    RETURNS_NULL,
    SCALAR_ABI,
    SHA2_HANDLER,
    TEXT_ENCODING,
    TEXT_HOLDING,
    VARIANT_ABI,
    XML_ABI,
)
from sqlbabel.python_runtime.exceptions import RegistrationError
from sqlbabel.python_runtime.types import Handler


def register_functions(
    *, connection: Any, functions: Sequence[Mapping[str, Any]], handlers: Mapping[str, Handler]
) -> None:
    """Register `python_functions` by handler; none if one has an unknown ABI or no handler."""
    import duckdb

    builtins: dict[str, Handler] = {
        SHA2_HANDLER: lambda text, bits: {
            224: hashlib.sha224,
            384: hashlib.sha384,
            512: hashlib.sha512,
        }[bits](text.encode(TEXT_ENCODING)).hexdigest(),
        "__SQLBABEL_CHECK_XML": check_xml,
        "__SQLBABEL_PARSE_XML": lambda doc, flag: parse_xml(document=doc, literal=flag),
        "__SQLBABEL_XMLGET": lambda doc, tag, index: xml_get(document=doc, tag=tag, instance=index),
        "__SQLBABEL_XML_TEXT": xml_text,
        "__SQLBABEL_XML_GENERATE": xml_generate,
        "__SQLBABEL_XML_JSON": xml_json,
    }

    if duckdb.__version__ != PINNED_DUCKDB_VERSION:
        raise RegistrationError(
            f"duckdb {duckdb.__version__} is installed; SQLBabel's runtime needs "
            f"{PINNED_DUCKDB_VERSION}, the release it links"
        )
    for function in functions:
        name: str = function["name"]
        abi: str = function["abi"]
        if name.upper() == SHA2_HANDLER:
            if (
                abi != DIGEST_ABI
                or name != SHA2_HANDLER
                or any(key.upper() == name for key in handlers)
            ):
                raise RegistrationError(f"function {name}: reserved digest handler")
            continue
        if abi == XML_ABI and name in builtins:
            continue
        if abi not in (SCALAR_ABI, VARIANT_ABI):
            raise RegistrationError(f"function {name}: unknown ABI `{abi}`")
        if name not in handlers:
            raise RegistrationError(f"function {name}: no handler")
    for function in functions:
        name = function["name"]
        abi = function["abi"]
        arguments: list[str] = list(function["arguments"])
        declared: str = function["returns"]
        returns: str = (
            TEXT_HOLDING if abi == VARIANT_ABI or declared.upper() == DOUBLE_TYPE else declared
        )
        connection.create_function(
            name,
            wrapped(
                handler=builtins[name] if abi in (XML_ABI, DIGEST_ABI) else handlers[name],
                abi=abi,
                arguments=arguments,
                returns=declared,
            ),
            [duckdb.sqltype(argument) for argument in arguments],
            duckdb.sqltype(returns),
            type="native",
            null_handling="default"
            if abi != XML_ABI and function["null_input"] == RETURNS_NULL
            else "special",
            side_effects=function["volatility"] != IMMUTABLE,
        )
