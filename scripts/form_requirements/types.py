"""The types a number has, and those an answer has."""

from __future__ import annotations

from scripts.form_requirements.models import DecimalType, FloatType, TextType, TruthType, WholeType

type NumberType = DecimalType | WholeType | FloatType

type AnswerType = NumberType | TruthType | TextType
