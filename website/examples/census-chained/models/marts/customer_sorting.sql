SELECT
    customer_id,
    COLLATION(name) AS name_order
FROM __ref("stg_customers")
