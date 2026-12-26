"""Route shards that cannot be read as they are."""


class ShardMismatch(ValueError):
    """A shard's name, content or retirement does not hold."""
