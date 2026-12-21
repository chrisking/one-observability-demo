# [feature] petstatusupdater-rs: EMF metric per status update

Issue: https://github.com/chrisking/claudefoundry/issues/100 (opened 2026-12-21T21:09:07Z)

Service: petstatusupdater-rs (the Rust port of petstatusupdater-node, a Lambda). Approved in #94 (B3).

Each successful status update also emits a CloudWatch metric in Embedded Metric Format (EMF), so adoptions can be graphed without code in CloudWatch.
- After an update succeeds (the response the function returns today for a successful update), the function writes exactly one line to stdout. The line is this JSON object, on one line:
  `{"_aws":{"Timestamp":<epoch ms>,"CloudWatchMetrics":[{"Namespace":"PetAdoptions","Dimensions":[["PetType","Availability"]],"Metrics":[{"Name":"PetStatusUpdates","Unit":"Count"}]}]},"PetType":"<the request's pettype>","Availability":"<yes|no, the value written to the table>","PetStatusUpdates":1}`
- `Timestamp` is the current time in milliseconds since the epoch.
- No metric line is written for a request that fails: an invalid body, a missing key, or a DynamoDB error.
- Nothing else changes: the response to every invocation and what is written to the table are exactly as today. Other log output may stay as it is.
