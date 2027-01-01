"""The types a number has, and those a column or an answer has."""

from __future__ import annotations

from scripts.form_requirements.models import (
    DecimalType,
    FloatType,
    ListType,
    TextType,
    TruthType,
    WholeType,
)

type NumberType = DecimalType | WholeType | FloatType | ListType

type AnswerType = NumberType | TruthType | TextType
