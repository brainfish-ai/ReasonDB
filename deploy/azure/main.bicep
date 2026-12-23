@description('Base name used for the container group and DNS label')
param namePrefix string = 'reasondb'

@description('Azure region for all resources')
param location string = resourceGroup().location

@description('DNS name label for the public FQDN (must be globally unique)')
param dnsNameLabel string

@description('Container CPU cores for the API server')
@minValue(1)
@maxValue(4)
param cpuCores int = 1

@description('Container memory in GB for the API server')
@minValue(1)
@maxValue(16)
param memoryInGB int = 2

@description('Azure Files share size in GB for /data')
@minValue(1)
@maxValue(1024)
param fileShareQuotaGB int = 20

@description('Docker image')
param image string = 'brainfishai/reasondb:latest'

@description('Enable API key authentication (defaults to true)')
@allowed([
  'true'
  'false'
])
param authEnabled string = 'true'

@secure()
@description('REASONDB_MASTER_KEY')
param masterKey string = ''

@secure()
@description('REASONDB_API_KEY for Cluster Console (falls back to masterKey when empty)')
param apiKey string = ''

@description('Optional LLM provider seed')
param llmProvider string = ''

@secure()
@description('Optional LLM API key seed')
param llmApiKey string = ''

@description('Optional LLM model override')
param llmModel string = ''

@description('Optional LLM base URL')
param llmBaseUrl string = ''

var storageAccountName = 'rd${uniqueString(resourceGroup().id, namePrefix)}'
var fileShareName = 'reasondb-data'
var containerGroupName = '${namePrefix}-aci'
var consoleApiKey = empty(apiKey) ? masterKey : apiKey

resource storageAccount 'Microsoft.Storage/storageAccounts@2023-05-01' = {
  name: storageAccountName
  location: location
  sku: {
    name: 'Standard_LRS'
  }
  kind: 'StorageV2'
  properties: {
    allowBlobPublicAccess: false
    // API version 2023-05-01 allows TLS1_2 as maximum; upgrade API version if TLS1_3 is needed.
    // For internet-facing API traffic, place a TLS 1.3 PQ-capable edge (e.g. Cloudflare / Front Door
    // / Caddy / Nginx with X25519MLKEM768 + HSTS) in front of the container group.
    minimumTlsVersion: 'TLS1_2'
    supportsHttpsTrafficOnly: true
  }
}

resource fileService 'Microsoft.Storage/storageAccounts/fileServices@2023-05-01' = {
  parent: storageAccount
  name: 'default'
}

resource fileShare 'Microsoft.Storage/storageAccounts/fileServices/shares@2023-05-01' = {
  parent: fileService
  name: fileShareName
  properties: {
    shareQuota: fileShareQuotaGB
  }
}

resource containerGroup 'Microsoft.ContainerInstance/containerGroups@2023-05-01' = {
  name: containerGroupName
  location: location
  properties: {
    osType: 'Linux'
    restartPolicy: 'Always'
    ipAddress: {
      type: 'Public'
      dnsNameLabel: dnsNameLabel
      ports: [
        {
          port: 4444
          protocol: 'TCP'
        }
        {
          port: 5173
          protocol: 'TCP'
        }
      ]
    }
    volumes: [
      {
        name: 'reasondb-data'
        azureFile: {
          shareName: fileShareName
          storageAccountName: storageAccount.name
          storageAccountKey: storageAccount.listKeys().keys[0].value
        }
      }
    ]
    containers: [
      {
        name: 'reasondb'
        properties: {
          image: image
          command: [
            'reasondb-server'
          ]
          ports: [
            {
              port: 4444
              protocol: 'TCP'
            }
          ]
          resources: {
            requests: {
              cpu: cpuCores
              memoryInGB: memoryInGB
            }
          }
          environmentVariables: [
            {
              name: 'REASONDB_HOST'
              value: '0.0.0.0'
            }
            {
              name: 'REASONDB_PORT'
              value: '4444'
            }
            {
              name: 'REASONDB_PATH'
              value: '/data/reasondb.redb'
            }
            {
              name: 'REASONDB_AUTH_ENABLED'
              value: authEnabled
            }
            {
              name: 'REASONDB_LLM_PROVIDER'
              value: llmProvider
            }
            {
              name: 'REASONDB_MODEL'
              value: llmModel
            }
            {
              name: 'REASONDB_LLM_BASE_URL'
              value: llmBaseUrl
            }
            {
              name: 'REASONDB_MASTER_KEY'
              secureValue: masterKey
            }
            {
              name: 'REASONDB_LLM_API_KEY'
              secureValue: llmApiKey
            }
          ]
          volumeMounts: [
            {
              name: 'reasondb-data'
              mountPath: '/data'
            }
          ]
        }
      }
      {
        name: 'reasondb-console'
        properties: {
          image: image
          command: [
            'reasondb-webui'
          ]
          ports: [
            {
              port: 5173
              protocol: 'TCP'
            }
          ]
          resources: {
            requests: {
              cpu: 1
              memoryInGB: 1
            }
          }
          environmentVariables: [
            {
              name: 'REASONDB_URL'
              value: 'http://localhost:4444'
            }
            {
              name: 'REASONDB_UI_HOST'
              value: '0.0.0.0'
            }
            {
              name: 'REASONDB_UI_PORT'
              value: '5173'
            }
            {
              name: 'REASONDB_API_KEY'
              secureValue: consoleApiKey
            }
          ]
        }
      }
    ]
  }
  dependsOn: [
    fileShare
  ]
}

output apiUrl string = 'http://${containerGroup.properties.ipAddress.fqdn}:4444'
output consoleUrl string = 'http://${containerGroup.properties.ipAddress.fqdn}:5173'
output fqdn string = containerGroup.properties.ipAddress.fqdn
output containerGroupName string = containerGroup.name
output storageAccountName string = storageAccount.name
