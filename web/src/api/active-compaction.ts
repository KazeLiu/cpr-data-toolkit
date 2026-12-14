import { account, array, boolean, object, request, text, version } from './index'

export interface ActiveCompactionConfig {
  enabled: boolean
  accountIds: string[]
}

function configuration(value: unknown): ActiveCompactionConfig {
  const row = object(value)
  return {
    enabled: boolean(row.enabled),
    accountIds: array(row.accountIds, text),
  }
}

export function getActiveCompaction() {
  return request('GET', 'api/active-compaction', undefined, (value) => {
    const data = object(value)
    return {
      version: version(data.version),
      value: configuration(data.value),
      accounts: array(data.accounts, account),
    }
  })
}

export function saveActiveCompaction(
  expectedVersion: number | null,
  value: ActiveCompactionConfig,
) {
  return request('POST', 'api/active-compaction/save', { expectedVersion, value }, (data) => {
    const row = object(data)
    return {
      version: version(row.version),
      value: configuration(row.value),
    }
  })
}
