# [feature] petlistadoptions-rs: pettype filter on /api/adoptionlist/

Issue: https://github.com/chrisking/claudefoundry/issues/99 (opened 2026-12-21T21:09:05Z)

Service: petlistadoptions-rs (the Rust port of petlistadoptions-py). Approved in #94 (B2).

`GET /api/adoptionlist/` takes a new query parameter, `pettype`.
- If it's absent or blank (empty or only whitespace), the response is exactly what it is today.
- Otherwise, the list contains only the adoptions whose `pettype` equals the value exactly (case-sensitive, e.g. `puppy`, `kitten`, `bunny`), in the same order as today. Adoptions with no `pettype` (for example, when the pet lookup failed) are left out when filtering.
- A value that matches nothing returns an empty JSON list with status 200.
- Nothing else changes: every request without `pettype` gets the same response as today, and other query parameters are still ignored. The other paths, the redirect from `/api/adoptionlist`, headers, status codes and error responses are unchanged too.
