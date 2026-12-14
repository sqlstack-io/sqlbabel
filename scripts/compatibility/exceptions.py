"""Inconsistent measurements cannot be scored."""


class InputMismatch(ValueError):
    """The pinned cases and committed baselines do not describe the same inputs."""
