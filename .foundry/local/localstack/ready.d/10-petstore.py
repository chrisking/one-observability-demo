"""LocalStack ready hook: the AWS resources petlistadoptions-py and petsearch-java read.

Pets come from src/cdk/scripts/seed.json, mounted at /seed/pets.json. The database secret
points at the compose Postgres, which trusts the internal network, so it holds no real
credential.
"""

import json

import boto3

kw = dict(
    endpoint_url="http://localhost:4566",
    region_name="us-east-1",
    aws_access_key_id="test",
    aws_secret_access_key="test",  # LocalStack's fixed dummy value
)
ssm = boto3.client("ssm", **kw)
ddb = boto3.client("dynamodb", **kw)
s3 = boto3.client("s3", **kw)
sm = boto3.client("secretsmanager", **kw)

TABLE = BUCKET = "petsearch"
SECRET = "petstore-rds-admin"

s3.create_bucket(Bucket=BUCKET)
ddb.create_table(
    TableName=TABLE,
    KeySchema=[{"AttributeName": "petid", "KeyType": "HASH"}],
    AttributeDefinitions=[{"AttributeName": "petid", "AttributeType": "S"}],
    BillingMode="PAY_PER_REQUEST",
)
ddb.get_waiter("table_exists").wait(TableName=TABLE)
with open("/seed/pets.json") as f:
    for pet in json.load(f):
        ddb.put_item(TableName=TABLE, Item={k: {"S": str(v)} for k, v in pet.items()})

sm.create_secret(
    Name=SECRET,
    SecretString=json.dumps(
        {
            "engine": "postgres",
            "host": "postgres",
            "port": 5432,
            "dbname": "adoptions",
            "username": "petadmin",
            "password": "unused",
        }
    ),
)
params = {
    "/petstore/dynamodbtablename": TABLE,
    "/petstore/s3bucketname": BUCKET,
    # Production points at CloudFront; locally a fixed placeholder host keeps URLs stable.
    "/petstore/imagescdnurl": "https://images.petstore.local",
    "/petstore/rdssecretarn": SECRET,
    "/petstore/searchapiurl": "http://petsearch:8080/api/search?",
}
for name, value in params.items():
    ssm.put_parameter(Name=name, Value=value, Type="String", Overwrite=True)
print("petstore seed complete")
