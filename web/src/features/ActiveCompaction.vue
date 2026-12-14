<script setup lang="ts">
import type { UpstreamAccount } from '../api'
import type { ActiveCompactionConfig } from '../api/active-compaction'
import { ZButton, ZCheckbox, ZDialog, ZSwitch, ZTag } from '@codex-proxy/ui'
import { computed, reactive, watch } from 'vue'
import { message } from '../api'
import { getActiveCompaction, saveActiveCompaction } from '../api/active-compaction'

const props = defineProps<{ active: boolean }>()

const state = reactive({
  version: null as number | null,
  enabled: false,
  accountIds: [] as string[],
  accounts: [] as UpstreamAccount[],
  confirmReload: false,
  loaded: false,
  busy: false,
  error: '',
  notice: '',
  saved: '',
})

function snapshot() {
  return JSON.stringify({
    enabled: state.enabled,
    accountIds: [...state.accountIds].sort(),
  })
}

const dirty = computed(() => state.loaded && snapshot() !== state.saved)
const selected = computed(() => new Set(state.accountIds))

const cards = computed(() => {
  const byId = new Set(state.accounts.map(item => item.id))
  const list = state.accounts.map(item => ({ ...item, missing: false }))
  for (const id of state.accountIds) {
    if (!byId.has(id)) {
      list.push({
        id,
        name: id,
        provider: 'unknown',
        enabled: false,
        missing: true,
      })
    }
  }
  return list
})

function apply(result: { version: number | null, value: ActiveCompactionConfig }) {
  state.version = result.version
  state.enabled = result.value.enabled
  state.accountIds = [...result.value.accountIds]
  state.loaded = true
  state.saved = snapshot()
}

async function load() {
  state.confirmReload = false
  state.busy = true
  state.error = ''
  state.notice = ''
  try {
    const result = await getActiveCompaction()
    state.accounts = result.accounts
    apply(result)
  }
  catch (error) {
    state.error = message(error)
  }
  finally {
    state.busy = false
  }
}

function disabled(id: string) {
  return state.busy || (!selected.value.has(id) && state.accountIds.length >= 1000)
}

function toggle(id: string, checked: boolean) {
  state.accountIds = checked
    ? [...state.accountIds, id]
    : state.accountIds.filter(item => item !== id)
  state.notice = ''
}

async function save() {
  state.busy = true
  state.error = ''
  state.notice = ''
  try {
    apply(await saveActiveCompaction(state.version, {
      enabled: state.enabled,
      accountIds: state.accountIds,
    }))
    state.notice = state.enabled ? '主动压缩已保存' : '已关闭主动压缩'
  }
  catch (error) {
    state.error = message(error)
  }
  finally {
    state.busy = false
  }
}

watch(() => props.active, (active) => {
  if (active && !state.loaded && !state.busy)
    void load()
}, { immediate: true })
</script>

<template>
  <div class="panel">
    <section class="section">
      <div class="section-heading">
        <div class="compaction-title">
          <h2>主动压缩</h2>
          <ZTag
            v-if="state.loaded"
            :type="dirty ? 'warning' : state.enabled ? 'success' : 'default'"
            size="small"
            round
          >
            {{ dirty ? '未保存' : state.enabled ? '已开启' : '未开启' }}
          </ZTag>
        </div>
        <div class="toolbar">
          <ZButton :loading="state.busy" :disabled="state.busy" @click="dirty ? state.confirmReload = true : load()">
            刷新设置与上游
          </ZButton>
          <ZButton
            type="primary"
            :loading="state.busy"
            :disabled="state.busy || !dirty || (state.enabled && !state.accountIds.length)"
            @click="save"
          >
            保存设置
          </ZButton>
        </div>
      </div>

      <p v-if="state.error" class="error" role="alert">
        {{ state.error }}
      </p>

      <template v-if="state.loaded">
        <div class="selection-bar compaction-bar">
          <ZSwitch v-model="state.enabled" :disabled="state.busy" label="开启主动压缩" />
          <span class="muted">
            {{
              state.enabled
                ? state.accountIds.length
                  ? `已选 ${state.accountIds.length} 个上游`
                  : '请勾选需要主动压缩的上游'
                : '勾选上游并开启后保存'
            }}
          </span>
          <span v-if="!dirty && state.notice" class="compaction-state status-success push-end" role="status">
            {{ state.notice }}
          </span>
        </div>

        <p class="field-help">
          需启用宿主 attempt 绑定，建议限定到 Codex 使用的 API密钥
          <br>
          估算达到 80 步或 90 次调用时，将客户端收到的总用量提高到 200 万 Token，是否压缩由客户端决定
        </p>

        <div v-if="!cards.length" class="empty">
          暂无可选上游，请先在宿主账号管理中添加上游账号
        </div>

        <div v-else class="upstream-grid" role="group" aria-label="选择需要主动压缩的上游">
          <ZCheckbox
            v-for="card in cards"
            :key="card.id"
            class="upstream-card"
            :class="{
              'upstream-card-selected': selected.has(card.id),
              'upstream-card-disabled': disabled(card.id),
            }"
            :model-value="selected.has(card.id)"
            :disabled="disabled(card.id)"
            @update:model-value="toggle(card.id, $event)"
          >
            <template #label>
              <span class="upstream-card-name" :title="card.name">
                <strong>{{ card.name }}</strong>
              </span>
              <span class="upstream-card-meta">
                <ZTag size="small" class="mono">
                  {{ card.provider }}
                </ZTag>
                <span
                  class="upstream-status"
                  :class="{
                    'upstream-status-active': !card.missing && card.enabled,
                    'upstream-status-missing': card.missing,
                  }"
                >
                  <span class="upstream-status-dot" aria-hidden="true" />
                  {{ card.missing ? '账号已移除' : card.enabled ? '已启用' : '已停用' }}
                </span>
              </span>
            </template>
          </ZCheckbox>
        </div>
      </template>
    </section>
    <ZDialog v-model="state.confirmReload" title="放弃未保存修改" type="warning">
      <p>刷新将重新读取已保存的开关和上游选择</p>
      <template #footer>
        <ZButton @click="state.confirmReload = false">
          继续编辑
        </ZButton>
        <ZButton type="primary" @click="load">
          放弃并刷新
        </ZButton>
      </template>
    </ZDialog>
  </div>
</template>

<style scoped>
.compaction-title {
  display: flex;
  align-items: center;
  gap: 10px;
}

.compaction-bar {
  justify-content: flex-start;
}

.compaction-state {
  font-size: var(--z-font-size-sm);
  font-weight: 500;
}

.upstream-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%, 260px), 1fr));
  gap: 12px;
  min-width: 0;
}

.upstream-card {
  display: flex;
  flex-direction: row-reverse;
  align-items: flex-start;
  gap: 12px;
  min-width: 0;
  padding: 15px 16px;
  border: 1px solid var(--z-color-border-secondary);
  border-radius: var(--z-border-radius-lg);
  background: var(--z-color-bg-container);
  cursor: pointer;
  user-select: none;
  transition:
    border-color 150ms ease,
    background-color 150ms ease,
    box-shadow 150ms ease,
    transform 150ms ease;
}

.upstream-card:hover:not(.upstream-card-disabled) {
  border-color: var(--z-color-primary-border-hover, var(--z-color-primary-border));
  background: var(--z-color-fill-quaternary);
}

.upstream-card:has(:focus-visible) {
  outline: 2px solid var(--z-color-primary);
  outline-offset: 2px;
}

.upstream-card-selected {
  border-color: var(--z-color-primary-border);
  background: var(--z-color-primary-container);
  box-shadow: var(--z-box-shadow-tertiary);
}

.upstream-card-selected:hover:not(.upstream-card-disabled) {
  border-color: var(--z-color-primary);
  background: var(--z-color-primary-container-hover, var(--z-color-primary-container));
}

.upstream-card-disabled {
  opacity: 0.65;
  cursor: not-allowed;
}

.upstream-card > :deep(span:last-child) {
  flex: 1;
}

.upstream-card-name {
  display: block;
  line-height: 1.35;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.upstream-card-name > strong {
  color: var(--z-color-text-heading, var(--z-color-text));
  font-weight: 600;
}

.upstream-card-selected .upstream-card-name > strong {
  color: var(--z-color-primary-on-container, var(--z-color-text));
}

.upstream-card-meta {
  display: flex;
  margin-top: 10px;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-width: 0;
}

.upstream-status {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: var(--z-font-size-sm);
  color: var(--z-color-text-secondary);
}

.upstream-status-dot {
  width: 7px;
  height: 7px;
  border-radius: 999px;
  background: var(--z-color-text-quaternary, var(--z-color-border));
}

.upstream-status-active .upstream-status-dot {
  background: var(--z-color-success);
}

.upstream-status-missing {
  color: var(--z-color-warning-text);
}

.upstream-status-missing .upstream-status-dot {
  background: var(--z-color-warning);
}

@media (prefers-reduced-motion: reduce) {
  .upstream-card {
    transition: none;
  }
}
</style>
