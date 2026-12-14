<script setup lang="ts">
import { onBeforeUnmount, onMounted, reactive } from 'vue'
import { host, message } from './api'
import SourceUpload from './components/SourceUpload.vue'
import ActiveCompaction from './features/ActiveCompaction.vue'
import ApiImport from './features/ApiImport.vue'
import KeyModels from './features/KeyModels.vue'
import ModelPriority from './features/ModelPriority.vue'
import ModelUa from './features/ModelUa.vue'
import Pricing from './features/Pricing.vue'

interface TabItem {
  id: string
  label: string
}

const tabs: TabItem[] = [
  { id: 'compaction', label: '主动压缩' },
  { id: 'priority', label: '模型上游优先级' },
  { id: 'key-models', label: '下游模型权限' },
  { id: 'ua', label: '模型UA定制' },
  { id: 'pricing', label: '模型批量定价' },
  { id: 'import', label: 'API密钥导入' },
]

const page = reactive({
  tab: 0,
  ready: false,
  error: '',
  sourceId: '',
  filename: '',
  uploadBusy: false,
  apiImportBusy: false,
})

function theme() {
  document.documentElement.dataset.theme = host().theme
}

function navigate(event: KeyboardEvent) {
  if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key))
    return
  event.preventDefault()
  page.tab
    = event.key === 'Home'
      ? 0
      : event.key === 'End'
        ? tabs.length - 1
        : (page.tab + (event.key === 'ArrowRight' ? 1 : -1) + tabs.length) % tabs.length
  document.getElementById(`tab-${page.tab}`)?.focus()
}

onMounted(() => {
  try {
    theme()
    page.ready = true
    window.addEventListener('codex-proxy-themechange', theme)
  }
  catch (error) {
    page.error = message(error)
  }
})

onBeforeUnmount(() => window.removeEventListener('codex-proxy-themechange', theme))
</script>

<template>
  <main class="toolkit">
    <p v-if="page.error" class="error" role="alert">
      {{ page.error }}
    </p>
    <template v-if="page.ready">
      <header class="toolkit-header">
        <nav class="tabs" role="tablist" aria-label="工具箱功能" @keydown="navigate">
          <button
            v-for="(tab, index) in tabs"
            :id="`tab-${index}`"
            :key="tab.id"
            role="tab"
            :aria-selected="page.tab === index"
            :aria-controls="`panel-${index}`"
            :tabindex="page.tab === index ? 0 : -1"
            type="button"
            class="toolkit-tab"
            @click="page.tab = index"
          >
            <svg
              v-if="tab.id === 'compaction'"
              class="toolkit-tab-icon"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.9"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="M4 14h6v6" />
              <path d="M20 10h-6V4" />
              <path d="M14 10 21 3" />
              <path d="M3 21 10 14" />
            </svg>
            <svg
              v-else-if="tab.id === 'priority'"
              class="toolkit-tab-icon"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.9"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="M3 6h13" />
              <path d="M3 12h9" />
              <path d="M3 18h5" />
              <path d="m17 14 3 3 3-3" />
              <path d="M20 17V7" />
            </svg>
            <svg
              v-else-if="tab.id === 'key-models'"
              class="toolkit-tab-icon"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.9"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
              <path d="m9 12 2 2 4-4" />
            </svg>
            <svg
              v-else-if="tab.id === 'ua'"
              class="toolkit-tab-icon"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.9"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <polyline points="16 18 22 12 16 6" />
              <polyline points="8 6 2 12 8 18" />
            </svg>
            <svg
              v-else-if="tab.id === 'pricing'"
              class="toolkit-tab-icon"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.9"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <circle cx="12" cy="12" r="9" />
              <path d="M14.5 9.5a2.5 2.5 0 0 0-2.5-2h-1a2 2 0 0 0 0 4h2a2 2 0 0 1 0 4h-1a2.5 2.5 0 0 1-2.5-2" />
              <path d="M12 6v12" />
            </svg>
            <svg
              v-else
              class="toolkit-tab-icon"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.9"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
              <polyline points="17 8 12 3 7 8" />
              <line x1="12" y1="3" x2="12" y2="15" />
            </svg>
            <span>{{ tab.label }}</span>
          </button>
        </nav>
      </header>

      <div v-show="page.tab === 0" id="panel-0" role="tabpanel" aria-labelledby="tab-0">
        <ActiveCompaction :active="page.tab === 0" />
      </div>
      <div v-show="page.tab === 1" id="panel-1" role="tabpanel" aria-labelledby="tab-1">
        <ModelPriority :active="page.tab === 1" />
      </div>
      <div v-show="page.tab === 2" id="panel-2" role="tabpanel" aria-labelledby="tab-2">
        <KeyModels :active="page.tab === 2" />
      </div>
      <div v-show="page.tab === 3" id="panel-3" role="tabpanel" aria-labelledby="tab-3">
        <ModelUa />
      </div>
      <div v-show="page.tab === 4" id="panel-4" role="tabpanel" aria-labelledby="tab-4">
        <Pricing />
      </div>
      <div v-show="page.tab === 5" id="panel-5" role="tabpanel" aria-labelledby="tab-5" class="panel">
        <SourceUpload
          :source-id="page.sourceId"
          :filename="page.filename"
          :locked="page.apiImportBusy"
          @busy="page.uploadBusy = $event"
          @changed="
            (id, filename) => {
              page.sourceId = id
              page.filename = filename
            }
          "
        />
        <ApiImport
          :source-id="page.sourceId"
          :locked="page.uploadBusy"
          :active="page.tab === 5"
          @busy="page.apiImportBusy = $event"
        />
      </div>
    </template>
  </main>
</template>
