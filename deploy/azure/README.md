# ReasonDB on Azure Container Instances

Deploys **API + Cluster Console** in one container group (shared network namespace) with an Azure Files volume at `/data`.

| File | Role |
|------|------|
| `main.bicep` | Source template |
| `azuredeploy.json` | ARM template for the Azure portal Deploy button (`az bicep build`) |

## Deploy from the portal

[![Deploy to Azure](https://aka.ms/deploytoazurebutton)](https://portal.azure.com/#create/Microsoft.Template/uri/https%3A%2F%2Fraw.githubusercontent.com%2Fbrainfish-ai%2FReasonDB%2Fmain%2Fdeploy%2Fazure%2Fazuredeploy.json)

Canonical URL (ARM on `main`):

```text
https://portal.azure.com/#create/Microsoft.Template/uri/https%3A%2F%2Fraw.githubusercontent.com%2Fbrainfish-ai%2FReasonDB%2Fmain%2Fdeploy%2Fazure%2Fazuredeploy.json
```

## Required parameter

- **dnsNameLabel** — globally unique DNS label for `*.<region>.azurecontainer.io`

## Outputs

- `apiUrl` — `http://<fqdn>:4444`
- `consoleUrl` — `http://<fqdn>:5173`

Image: `brainfishai/reasondb:latest` (server + `reasondb-webui`).
