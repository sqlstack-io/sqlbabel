"""The types a number has."""

from __future__ import annotations

from scripts.form_requirements.models import DecimalType, FloatType, WholeType

type NumberType = DecimalType | WholeType | FloatType
