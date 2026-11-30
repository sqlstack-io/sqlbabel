from sqlbabel import udf


@udf(arguments={"status": "VARCHAR"}, returns="VARCHAR")
def main(status):
    return None if status is None else status.title()
