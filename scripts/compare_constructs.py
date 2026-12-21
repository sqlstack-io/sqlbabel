"""Compare typed COUNT contracts to the exact Databricks route without changing its scores."""

from scripts.constructs.main.compare_constructs import compare_constructs


def main() -> None:
    compare_constructs()


if __name__ == "__main__":
    main()
