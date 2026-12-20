"""LocalStack ready hook: the adoptions table petstatusupdater-node writes.

Same key schema as production (src/cdk/lib/constructs/dynamodb.ts: partition key pettype,
sort key petid), seeded from src/cdk/scripts/seed.json. Production uses one table for this
and for petsearch-java; locally petsearch reads its own "petsearch" table (10-petstore.py,
keyed on petid alone), which its approved oracle depends on, so the two stay separate here.
"""

import json

import boto3

ddb = boto3.client(
    "dynamodb",
    endpoint_url="http://localhost:4566",
    region_name="us-east-1",
    aws_access_key_id="test",
    aws_secret_access_key="test",  # LocalStack's fixed dummy value
)

TABLE = "petadoptions"

ddb.create_table(
    TableName=TABLE,
    KeySchema=[
        {"AttributeName": "pettype", "KeyType": "HASH"},
        {"AttributeName": "petid", "KeyType": "RANGE"},
    ],
    AttributeDefinitions=[
        {"AttributeName": "pettype", "AttributeType": "S"},
        {"AttributeName": "petid", "AttributeType": "S"},
    ],
    BillingMode="PAY_PER_REQUEST",
)
ddb.get_waiter("table_exists").wait(TableName=TABLE)
with open("/seed/pets.json") as f:
    for pet in json.load(f):
        ddb.put_item(TableName=TABLE, Item={k: {"S": str(v)} for k, v in pet.items()})
