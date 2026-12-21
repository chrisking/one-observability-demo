# [feature] petsearch-rs: availability filter on /api/search

Issue: https://github.com/chrisking/claudefoundry/issues/98 (opened 2026-12-21T21:09:04Z)

Service: petsearch-rs (the Rust port of petsearch-java). Approved in #94 (B1).

`GET /api/search` takes a new query parameter, `availability`.
- If it's absent or blank (empty or only whitespace), the response is exactly what it is today.
- Otherwise, only pets whose `availability` equals the value exactly (case-sensitive, e.g. `yes` or `no`) are returned. It combines with the existing filters (`pettype`/`pet_type`, `petcolor`/`pet_color`, `petid`/`pet_id`) as an AND.
- A value that matches no pet gives the same response as any other search that matches nothing.
- A repeated `availability` is joined with commas, the same as the other filters, so `availability=yes&availability=no` matches nothing.
- Nothing else changes: every request without `availability` gets the same response as today. The other paths, headers, status codes and error bodies are unchanged too.
