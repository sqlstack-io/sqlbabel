"""Index one DuckDB writer against reader exports and frozen route observations."""

from scripts.compatibility.main.index_writer import index_writer


def main() -> None:
    index_writer()


if __name__ == "__main__":
    main()
