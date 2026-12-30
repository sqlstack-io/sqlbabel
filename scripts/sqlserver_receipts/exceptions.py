"""SQL Server receipt failures."""


class ReceiptMismatch(ValueError):
    """An inconsistent recording or a parser verdict contradicting the engine."""
