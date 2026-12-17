# ReasonDB on Google Cloud Run

One-click deploy of the ReasonDB **HTTP API** to Cloud Run.

Cloud Run is single-port, so this package starts **`reasondb-server` only** (no Cluster Console). For API + console together, use the [AWS CloudFormation](../../aws/cloudformation/reasondb.yaml) or [Azure](../../azure/) templates.

## Deploy with the Cloud Run button

[![Run on Google Cloud](https://deploy.cloud.run/button.svg)](https://deploy.cloud.run/?git_repo=https://github.com/brainfish-ai/ReasonDB&dir=deploy/gcp/cloud-run)

Canonical URL:

```text
https://deploy.cloud.run/?git_repo=https://github.com/brainfish-ai/ReasonDB&dir=deploy/gcp/cloud-run
```

## What this builds

| File | Role |
|------|------|
| `Dockerfile` | `FROM brainfishai/reasondb:latest` + Cloud Run entrypoint |
| `entrypoint-cloudrun.sh` | Maps `$PORT` → `REASONDB_PORT` and execs `reasondb-server` |
| `app.json` | Cloud Run Button env prompts |

## Notes

- Storage under `/tmp` is **ephemeral**. Prefer AWS/Azure/GCP VM templates for persistent `/data`.
- Optional LLM seed vars: `REASONDB_LLM_PROVIDER`, `REASONDB_LLM_API_KEY`, `REASONDB_MODEL`, `REASONDB_LLM_BASE_URL`.
- Optional auth: `REASONDB_AUTH_ENABLED`, `REASONDB_MASTER_KEY`.
