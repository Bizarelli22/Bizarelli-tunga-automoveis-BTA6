import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { open } from '@tauri-apps/plugin-dialog'
import {
  advancedEngineFields,
  advancedGroup,
  advancedGroups,
  advancedOverrideFields,
  autoCenterOptions,
  friendlyDescriptions,
  gameTabLaunchFields,
  dualsenseFields,
  gameTabPathKeys,
  graphicsTabFields,
  holdToggleOptions,
  icons,
  isBinarySwitchDef,
  keybindContextTabs,
  keybindGroups,
  type KeybindContext,
  launchFields,
  menuSideButtonsOptions,
  pathFields,
  postfxFields,
  qualityManualFields,
  worldFields,
  promptStyleOptions,
  qolDriveStyleOptions,
  qolTriggerOptions,
  runtimeHighlights,
  segmentedTitleControls,
  settingsTabs,
  sprintModeOptions,
  upscalingTabFields,
  vehicleShiftConfirmOptions,
  type LaunchFieldMeta,
  type SegmentedOption,
} from './controls'
import { LAUNCHER_LANGUAGES, setLanguage, setSystemLanguage, t } from './i18n'
import {
  applyThemeToDocument,
  buildThemeForPreset,
  contrastInkForHex,
  CORE_TOKEN_KEYS,
  detectActivePreset,
  formatCssTokensSnippet,
  getPreset,
  hasCustomTokenOverrides,
  isValidHex,
  normalizeHex,
  PALETTE_PRESETS,
  resolveEffectiveTokens,
  THEME_TOKENS,
} from './palette'
import type {
  AutoCenterMode,
  Bindings,
  BindingsPayload,
  Bootstrap,
  Config,
  Definition,
  Hardware,
  HoldToggleMode,
  Language,
  LaunchOptions,
  LauncherSyncPayload,
  LiveTelemetry,
  LogFilter,
  LogLine,
  MenuSideButtonsMode,
  ModEntry,
  OptimizeAction,
  OptimizeOutcome,
  OptimizePlan,
  Package,
  PathCheckState,
  Paths,
  PrefetchReport,
  PresetId,
  ProcessKind,
  ProcessStatus,
  PromptStyle,
  QolConfig,
  QolDriveStyle,
  QolTriggerMode,
  QualityPreset,
  RuntimeProgress,
  SaveSource,
  SettingsAuditReport,
  SetupCheck,
  SettingsTab,
  ShaderStats,
  SprintMode,
  VramPreflight,
  StoredLogLine,
  Tab,
  UpdateInfo,
  UpdateProgress,
  UpdateTarget,
  Values,
  VehicleShiftConfirmMode,
} from './types'
import './theme.css'
import './style.css'
import './shell.css'

const TABS: { id: Tab; label: string; icon: string }[] = [
  { id: 'Play', label: 'Play', icon: icons.play },
  { id: 'Settings', label: 'Settings', icon: icons.settings },
  { id: 'Saves', label: 'Saves', icon: icons.folder },
  { id: 'Mods', label: 'Mods', icon: icons.spark },
  { id: 'Setup', label: 'System', icon: icons.setup },
  { id: 'Runtimes', label: 'Runtimes', icon: icons.runtimes },
  { id: 'Console', label: 'Logs', icon: icons.console },
]

const TITLE_CASE: Values = {
  default: 'Auto',
  borderless: 'Borderless',
  windowed: 'Windowed',
  dlss: 'DLSS',
  fsr: 'FSR',
  xess: 'XeSS',
  rcas: 'RCAS',
  cas: 'CAS',
  off: 'Off',
  on: 'On',
  boost: 'Boost',
  hardware: 'Hardware',
  native: 'Native / DLAA (Experimental)',
  quality: 'Quality',
  balanced: 'Balanced',
  performance: 'Perf',
  'ultra quality': 'Ultra Quality',
  'ultra performance': 'Ultra Perf',
  '2x': '2×',
  '3x': '3×',
  '4x': '4×',
  low: 'Low',
  medium: 'Medium',
  high: 'High',
  ultra: 'Ultra',
  full: 'Full',
}

const MAX_LOG_LINES = 8000
const app = document.querySelector<HTMLDivElement>('#app')!

/* Application State */
let boot: Bootstrap
let config: Config
let tab: Tab = 'Play'
let hardware: Hardware | undefined
let vramPreflight: VramPreflight | null = null
let values: Values = {}
let definitions = new Map<string, Definition>()
let process: ProcessStatus | undefined
let starting = false
let stopping = false
let modsList: ModEntry[] = []
let modsLoading = false
let qolConfig: QolConfig | null = null
let qolSaveTimer: number | undefined
interface VisualTuning {
  maskFalloff: number
  stippleDamp: number
  fsrReactiveScale: number
  fsrShadingScale: number
  exposureEv: number
  contrast: number
  saturation: number
  shadowLift: number
}
type VisualTuningKey = keyof VisualTuning
let visualTuning: VisualTuning | null = null
let visualTuningLoading = false
let visualTuningSaveTimer: number | undefined
let runtimeBusy = false
let runtimeLoading = false
let runtimeProgress: RuntimeProgress | undefined
let updateInfo: UpdateInfo | undefined
let updateChecking = false
let updateInstalling = false
let updateProgress: UpdateProgress | undefined
let updateDismissed = false
let updatePanelPinned = false
let packages: Package[] = []
let runtimesChecked = false
let runtimeRequest = 0
let settingsRequest = 0
let configQueue: Promise<void> = Promise.resolve()
let settingsQueue: Promise<void> = Promise.resolve()
let pendingSettingWrites: Values = {}
let settingFlushTimer: number | undefined
let savingCount = 0
let saveFlashText = ''
let saveFlashTimer: number | undefined
let ready = false
let pathStates: Record<keyof Paths, PathCheckState> = {
  gameDir: { state: 'missing', detail: 'Checking…' },
  larpExe: { state: 'missing', detail: 'Checking…' },
  dataDir: { state: 'missing', detail: 'Checking…' },
  cacheDir: { state: 'missing', detail: 'Checking…' },
  bindings: { state: 'optional', detail: 'Optional' },
  shaderReplace: { state: 'optional', detail: 'Auto' },
}
type NoticeAction = { label: string; action: string; primary?: boolean }
let notice: { text: string; error: boolean; actions?: NoticeAction[] } | undefined
let logLines: StoredLogLine[] = []
let logFilter: LogFilter = 'all'
let autoScroll = true
let search = ''
let settingsTab: SettingsTab = 'graphics'
let advancedSettingsMode = false
let qualityPresets: QualityPreset[] = []
let optimizeOpen = false
let optimizeLoading = false
let optimizeApplying = false
let optimizePlan: OptimizePlan | null = null
let optimizeSelection: Record<string, { checked: boolean; mode: 'ecoqos' | 'close' }> = {}
let prefetchReport: PrefetchReport | null = null
let prefetchRunning = false
let prefetchTriggered = false
let untestedOpen = false
let paletteOpen = false
let tokensOpen = false
let colorSaveTimer: number | undefined
let copyFeedbackTimer: number | undefined
let bindingsState: Bindings | undefined
let bindingsPath = ''
let bindingsExists = false
let bindingsLoading = false
let bindingsError: string | undefined
let bindingsSaveTimer: number | undefined
let capturingBind: { action: string; index: number | null } | null = null
let keybindContext: KeybindContext = 'all'
let keybindSearch = ''
let keybindConflict: { token: string; targetAction: string; otherAction: string; previousToken: string | null } | null = null
let lookKeysOpen = false

let telemetry: LiveTelemetry = { startedAt: null, fps: null, frameMs: null }
let shaderStats: ShaderStats = { translated: null, total: null, cached: null, pipelines: null }
let shaderPipelineSum = 0

/* ============================================================================
 * Utilities
 * ============================================================================ */

function el<T extends HTMLElement = HTMLElement>(id: string): T | null {
  return document.getElementById(id) as T | null
}

function esc(value: unknown): string {
  return String(value ?? '').replace(/[&<>"']/g, ch => ({
    '&': '&amp;',
    '<': '&lt;',
    '>': '&gt;',
    '"': '&quot;',
    "'": '&#39;',
  })[ch]!)
}

function displayToken(value: string): string {
  return TITLE_CASE[value] ?? value
}

function baseName(path: string): string {
  const clean = path.replace(/[\\/]+$/, '')
  return clean.split(/[\\/]/).pop() || clean
}

function formatBytes(bytes: number): string {
  if (bytes >= 1024 ** 3) return (bytes / 1024 ** 3).toFixed(1).replace(/\.0$/, '') + ' GiB'
  if (bytes >= 1024 ** 2) return (bytes / 1024 ** 2).toFixed(1).replace(/\.0$/, '') + ' MiB'
  if (bytes >= 1024) return Math.round(bytes / 1024) + ' KiB'
  return bytes + ' B'
}

function formatDuration(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000))
  const hours = Math.floor(totalSec / 3600)
  const mins = Math.floor((totalSec % 3600) / 60)
  const secs = totalSec % 60
  const pad = (n: number) => String(n).padStart(2, '0')
  return hours > 0 ? `${pad(hours)}:${pad(mins)}:${pad(secs)}` : `${pad(mins)}:${pad(secs)}`
}

function formatTimestamp(): string {
  const d = new Date()
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`
}

function compactGpuName(gpu: string | null | undefined): string {
  if (!gpu) return hardware ? 'No GPU reported' : 'Detecting…'
  return gpu
    .replace(/\bNVIDIA\s+GeForce\s+/i, '')
    .replace(/\bAMD\s+Radeon\s+/i, 'Radeon ')
    .replace(/\bIntel\(R\)\s+/i, 'Intel ')
    .replace(/\(TM\)|\(R\)/g, '')
    .replace(/\s+/g, ' ')
    .trim()
}

/** What "Install All Missing" fetches (runtimes.rs install(): keep the two in step). */
const CORE_RUNTIME_IDS = new Set(['shaders', 'agility', 'sdl', 'fsr'])
function coreRuntimes(): Package[] {
  const tailored = packages.filter(p => p.tier === 'required' || p.tier === 'recommended')
  return tailored.length ? tailored : packages.filter(p => CORE_RUNTIME_IDS.has(p.id))
}

function tierBadgeLabel(tier: Package['tier']): string {
  switch (tier) {
    case 'required':
      return 'Obrigatório'
    case 'recommended':
      return 'Recomendado p/ sua GPU'
    case 'not_needed':
      return 'Outra GPU (Opcional)'
    default:
      return 'Opcional'
  }
}

function shortHash(sha?: string | null): string {
  return sha ? sha.slice(0, 8) : '—'
}

function isNvidiaGpu(): boolean {
  // Default to non-NVIDIA when the GPU could not be read so DLSS is never forced on AMD/Intel.
  return Boolean(hardware?.gpu && /nvidia|geforce|rtx|gtx/i.test(hardware.gpu))
}

function isIntelGpu(): boolean {
  return Boolean(hardware?.gpu && /\bintel\b|\barc\b/i.test(hardware.gpu))
}

function vramGiB(): number {
  return (hardware?.vramBytes ?? 0) / 2 ** 30
}

function upscalerOptions(): SegmentedOption[] {
  if (isNvidiaGpu()) return segmentedTitleControls.upscaler
  return segmentedTitleControls.upscaler.map(opt =>
    opt.value === 'dlss'
      ? { ...opt, disabled: true, title: 'Requer placa NVIDIA GeForce RTX — use FSR ou XeSS na sua GPU.' }
      : opt,
  )
}

function frameGeneratorOptions(): SegmentedOption[] {
  if (isNvidiaGpu()) return segmentedTitleControls.frame_generator
  return segmentedTitleControls.frame_generator.map(opt =>
    opt.value === 'dlss'
      ? { ...opt, disabled: true, title: 'DLSS Frame Generation requer NVIDIA RTX — use FSR ou XeSS.' }
      : opt,
  )
}

function consoleProfileOptions(): SegmentedOption[] {
  const vram = vramGiB()
  const lowVram = vram > 0 && vram < 10.5
  return [
    { value: 'series-s', label: 'Series S' },
    {
      value: 'series-x',
      label: 'Series X',
      title: lowVram
        ? `Sua GPU possui ${vram.toFixed(1)} GB VRAM. Series X exige ≥ 11 GB e pode causar queda para ~8 FPS; prefira Series S.`
        : 'Perfil completo Xbox Series X (recomendado para ≥ 12 GB VRAM).',
    },
  ]
}

function frameGenerationOptions(): SegmentedOption[] {
  const gen = settingValue('frame_generator')
  const xessNonIntel = gen === 'xess' && !isIntelGpu()
  const fsrOnly2x = gen === 'fsr'
  if (!xessNonIntel && !fsrOnly2x) return segmentedTitleControls.frame_generation
  const reason = fsrOnly2x
    ? 'FSR Frame Generation supports 2× only.'
    : 'Intel XeSS Frame Generation runs at 2× on NVIDIA/AMD GPUs (3×/4× require Intel Arc).'
  return segmentedTitleControls.frame_generation.map(opt =>
    opt.value === '3x' || opt.value === '4x' ? { ...opt, disabled: true, title: reason } : opt,
  )
}

function larpRootDir(): string {
  return config.paths.larpExe.replace(/[\\/][^\\/]+$/, '')
}

function isBusyProcess(): boolean {
  return starting || !!process?.active
}

function settingValue(key: string): string {
  return pendingSettingWrites[key] ?? values[key] ?? 'default'
}

function isTitleModified(key: string): boolean {
  return settingValue(key) !== 'default'
}

function isLaunchModified(key: keyof LaunchOptions): boolean {
  return config.launch[key] !== boot.defaultLaunch[key]
}

function isFieldModified(key: string): boolean {
  if (key === 'resolution') return config.launch.resolution !== boot.defaultLaunch.resolution
  const def = definitions.get(key)
  if (def && !def.launchOnly) return isTitleModified(key)
  return isLaunchModified(key as keyof LaunchOptions)
}

function dlssFgStackState(): {
  checked: boolean
  dlssReady: boolean
  streamlineReady: boolean
  mfgReady: boolean
  missingIds: string[]
} {
  if (!runtimesChecked || packages.length === 0) {
    return { checked: false, dlssReady: false, streamlineReady: false, mfgReady: false, missingIds: [] }
  }
  const ok = (id: string) => {
    const p = packages.find(pkg => pkg.id === id)
    return !!p && p.status !== 'Missing'
  }
  const dlssReady = ok('dlss')
  const streamlineReady = ok('streamline')
  const mfgReady = ok('mfg')
  const missingIds: string[] = []
  if (!dlssReady) missingIds.push('dlss')
  if (!streamlineReady) missingIds.push('streamline')
  if (!mfgReady) missingIds.push('mfg')
  return { checked: true, dlssReady, streamlineReady, mfgReady, missingIds }
}

/** Contextual dimming rules inspired by Downhill Revived (`when` + `offHint`). */
function getFieldDimState(key: string): { disabled: boolean; offHint?: string } {
  const up = settingValue('upscaler')
  const fg = settingValue('frame_generation')
  const fgOff = fg === 'default' || fg === 'off'
  const gen = settingValue('frame_generator')

  if (key === 'upscaler_mode' || key === 'upscaler_sharpening') {
    if (up === 'off') return { disabled: true, offHint: 'Only when Upscaler is enabled.' }
  }
  if (key === 'dlssPreset' || key === 'ray_reconstruction' || key === 'dlssInt8') {
    if (up === 'off' || up === 'fsr' || up === 'xess') {
      return { disabled: true, offHint: 'Only when Upscaler is set to DLSS or Auto.' }
    }
  }
  if (key === 'upscaler_sharpener') {
    if (up === 'off' || up === 'fsr') {
      return { disabled: true, offHint: 'Ativo com DLSS ou XeSS (FSR usa seu próprio RCAS interno).' }
    }
    const sharp = settingValue('upscaler_sharpening')
    if (sharp === 'off') {
      return { disabled: true, offHint: 'Turn on Upscaler Sharpening above to choose RCAS or CAS.' }
    }
  }
  if (key === 'frame_generator') {
    if (fgOff) return { disabled: true, offHint: 'Turn on Frame Generation above to choose DLSS, FSR, or XeSS.' }
  }
  if (key === 'useMfgUnlocker') {
    if (fgOff) return { disabled: true, offHint: 'Turn on Frame Generation above to use MFG-Unlocker.' }
    if (gen === 'fsr' || gen === 'xess') return { disabled: true, offHint: 'Only used with DLSS Frame Generation.' }
  }
  return { disabled: false }
}

/* ============================================================================
 * Notices & Instant Auto-Save Persistence
 * ============================================================================ */

function setNotice(text?: unknown, error = false, actions?: NoticeAction[]): void {
  notice = text === undefined || text === '' ? undefined : { text: String(text), error, actions }
  renderNotice()
}

function refineFailureNotice(raw: string): { text: string; actions: NoticeAction[] } {
  const isPagefileOom = /os error 1455|virtual memory \/ pagefile|paging file is too small/i.test(raw)
  const isGpuReset = /0x887a000[567]|gpu driver reset|device removed/i.test(raw)
  const isVramOrOom = !isPagefileOom && /0xc0000409|out of vram/i.test(raw)
  const missingFixes = setupChecks.filter(c => c.fix && c.id !== 'gpu' && c.id !== 'driver')
  const warnings = setupChecks.filter(c => (c.status === 'bad' || c.status === 'warn') && !c.fix)

  const actions: NoticeAction[] = []
  if (missingFixes.length > 0) {
    actions.push({ label: `Apply missing fixes (${missingFixes.length})`, action: 'setup-apply-all', primary: true })
    actions.push({ label: 'Open PC Setup', action: 'notice-open-setup' })
  }

  if (isPagefileOom) {
    const pf = setupChecks.find(c => c.id === 'pagefile')
    if (pf?.fix) {
      return {
        text: `Windows ran out of virtual memory / pagefile (os error 1455): ${pf.detail} Click below to set your pagefile to System Managed, then restart Windows.`,
        actions: [
          { label: 'Set Pagefile to System Managed', action: 'setup-apply-all', primary: true },
          { label: 'Open PC Setup', action: 'notice-open-setup' },
          { label: 'Open Logs Folder', action: 'open-logs' },
        ],
      }
    }
    const detail = pf?.status === 'warn' ? ` ${pf.detail}` : ' Free up 20+ GB on your Windows drive (or add a pagefile on another SSD) and close browsers/heavy apps.'
    return {
      text: `Windows ran out of virtual memory / pagefile (os error 1455): Commit limit was exhausted.${detail}`,
      actions: [
        { label: 'Open PC Setup', action: 'notice-open-setup' },
        { label: 'Open Logs Folder', action: 'open-logs' },
      ],
    }
  }

  if (isGpuReset || isVramOrOom) {
    const code = /0x887a0006/i.test(raw)
      ? '0x887A0006'
      : /0x887a0007/i.test(raw)
        ? '0x887A0007'
        : isVramOrOom
          ? '0xC0000409'
          : '0x887A0005'
    const prefix = isVramOrOom
      ? `Out of VRAM / memory (${code})`
      : `GPU Driver Reset / Device Removed (${code})`

    if (missingFixes.length > 0) {
      const names = missingFixes.map(c => c.title).join(', ')
      return {
        text: `${prefix}: ${missingFixes.length} PC Setup ${missingFixes.length === 1 ? 'fix is' : 'fixes are'} not applied yet (${names}). Apply them below and try again.`,
        actions: [...actions, { label: 'Open Logs Folder', action: 'open-logs' }],
      }
    }

    // All PC Setup fixes are already applied — only suggest settings not yet lowered.
    const tips: string[] = []
    const tex = String(settingValue('texture_detail') ?? 'default').toLowerCase()
    if (tex === 'default' || tex === 'full' || tex === '0') tips.push('lower Texture Detail (-1 or -2)')
    const fg = String(settingValue('frame_generation') ?? 'off').toLowerCase()
    if (fg !== 'off' && fg !== 'default' && fg !== '0') tips.push('try Frame Generation Off')
    const mode = String(settingValue('upscaler_mode') ?? '').toLowerCase()
    if (mode === 'native' || mode === 'ultra quality' || mode === 'quality') {
      tips.push('lower Upscaler Mode to Balanced or Performance')
    }
    if (config.launch.console === 'series-x') {
      tips.push('try Series S profile to cut VRAM usage')
    }
    if (warnings.length > 0) {
      tips.push(`check ${warnings.map(w => w.title).join(', ')} in PC Setup`)
    }
    tips.push('close browsers and overlays (Discord, GeForce Experience, RivaTuner)')

    const nextStep = tips.length > 0 ? `To reduce GPU memory pressure: ${tips.join('; ')}.` : ''
    return {
      text: `${prefix}: your PC Setup checks already pass. ${nextStep} If it keeps happening, share your logs from Open Logs Folder.`,
      actions: [
        { label: 'Open Graphics Settings', action: 'notice-open-graphics', primary: true },
        { label: 'Open Logs Folder', action: 'open-logs' },
      ],
    }
  }

  actions.push({ label: 'Open Logs Folder', action: 'open-logs' })
  return { text: raw, actions }
}

function renderNotice(): void {
  const host = el('notice')
  if (!host) return
  if (!notice) {
    host.hidden = true
    return
  }
  host.hidden = false
  host.classList.toggle('error', notice.error)
  const actionsHtml = notice.actions?.length
    ? `<div class="notice-actions">${notice.actions
        .map(a => `<button type="button" class="btn sm${a.primary ? ' primary' : ''}" data-action="${esc(a.action)}"><span>${esc(a.label)}</span></button>`)
        .join('')}</div>`
    : ''
  host.innerHTML = `<div class="notice-body"><span>${esc(notice.text)}</span>${actionsHtml}</div>
    <button type="button" class="notice-close" data-action="dismiss-notice" aria-label="Dismiss notice">${icons.close}</button>`
}

function flashSaved(label: string): void {
  saveFlashText = label
  window.clearTimeout(saveFlashTimer)
  updateSyncPill()
  saveFlashTimer = window.setTimeout(() => {
    saveFlashText = ''
    updateSyncPill()
  }, 2400)
}

function updateSyncPill(): void {
  const pill = el('settings-sync-pill')
  if (!pill) return
  if (savingCount > 0) {
    pill.classList.add('is-busy')
    pill.innerHTML = `<span class="dot live"></span><span>Saving…</span>`
  } else if (saveFlashText) {
    pill.classList.remove('is-busy')
    pill.innerHTML = `<span class="dot ok"></span><span>${esc(saveFlashText)}</span>`
  } else {
    pill.classList.remove('is-busy')
    pill.innerHTML = `<span class="dot ok"></span><span>Auto-saved</span>`
  }
  pill.classList.toggle('is-flash', savingCount === 0 && !!saveFlashText)
  pill.title = 'Changes save automatically'
}

function saveConfig(flashLabel?: string): Promise<void> {
  const snapshot = structuredClone(config)
  savingCount++
  updateSyncPill()
  const write = configQueue.then(() => invoke<void>('save_config', { config: snapshot }))
  configQueue = write
    .then(() => {
      if (flashLabel) flashSaved(`Saved · ${flashLabel}`)
    })
    .catch(error => setNotice(error, true))
    .finally(() => {
      savingCount = Math.max(0, savingCount - 1)
      updateSyncPill()
    })
  return write
}

function flushSettingWrites(flashLabel?: string): Promise<void> {
  window.clearTimeout(settingFlushTimer)
  settingFlushTimer = undefined
  const batch = { ...pendingSettingWrites }
  const keys = Object.keys(batch)
  if (!keys.length) return settingsQueue
  pendingSettingWrites = {}

  if (!config.paths.dataDir) {
    setNotice('Configure Data Directory in Settings → Game & Paths to save settings.ini.', true)
    return Promise.resolve()
  }

  savingCount++
  settingsRequest++
  updateSyncPill()
  const dataDir = config.paths.dataDir
  const write = settingsQueue.then(() => invoke<Values>('save_settings', { dataDir, changes: batch }))
  settingsQueue = write
    .then(result => {
      values = result
      if (flashLabel) flashSaved(`Saved · ${flashLabel}`)
    })
    .catch(error => {
      setNotice(error, true)
      void refreshSettings()
    })
    .finally(() => {
      savingCount = Math.max(0, savingCount - 1)
      updateSyncPill()
    })
  return settingsQueue
}

function saveTitleSetting(key: string, nextValue: string, label?: string, debounceMs = 0): void {
  if (nextValue === 'default') delete values[key]
  else values[key] = nextValue
  pendingSettingWrites[key] = nextValue

  // Clamp 3x/4x down to 2x when switching to a generator that caps this GPU at 2x.
  if (key === 'frame_generator' && (nextValue === 'fsr' || (nextValue === 'xess' && !isIntelGpu()))) {
    const fg = settingValue('frame_generation')
    if (fg === '3x' || fg === '4x') {
      values.frame_generation = '2x'
      pendingSettingWrites.frame_generation = '2x'
    }
  }

  const readable = label ?? definitions.get(key)?.label ?? key
  const valLabel = nextValue === 'default' ? 'Auto' : formatChoiceLabel(nextValue)
  const flashMsg = `${readable}: ${valLabel}`

  if (debounceMs > 0) {
    window.clearTimeout(settingFlushTimer)
    settingFlushTimer = window.setTimeout(() => {
      void flushSettingWrites(flashMsg)
    }, debounceMs)
  } else {
    void flushSettingWrites(flashMsg)
  }
}

function scheduleColorSave(): void {
  window.clearTimeout(colorSaveTimer)
  colorSaveTimer = window.setTimeout(() => {
    void saveConfig().catch(() => undefined)
  }, 220)
}

/* ============================================================================
 * Live Process Log Parsing (FPS & Shader Prep Counters)
 * ============================================================================ */

function resetLiveMetrics(kind: ProcessKind): void {
  telemetry = { startedAt: Date.now(), fps: null, frameMs: null }
  if (kind === 'shaders') {
    shaderStats = { translated: null, total: null, cached: null, pipelines: null }
    shaderPipelineSum = 0
  }
}

function ingestLogMetrics(line: LogLine): void {
  const text = line.text
  if (process?.active && process.kind === 'play') {
    const fpsMatch = text.match(/\b(\d+(?:\.\d+)?)\s*fps(?:,\s*(\d+(?:\.\d+)?)\s*ms\/frame)?/i)
    if (fpsMatch) {
      const fps = Number.parseFloat(fpsMatch[1])
      if (Number.isFinite(fps)) telemetry.fps = fps
      if (fpsMatch[2]) {
        const ms = Number.parseFloat(fpsMatch[2])
        if (Number.isFinite(ms)) telemetry.frameMs = ms
      }
      updateHeroLiveReadout()
      updateTopbarLiveChip()
    }
  }

  if (process?.active && process.kind === 'shaders') {
    let changed = false
    const prog = text.match(/PROGRESS\s+(\d+)\/(\d+)/i)
    if (prog) {
      shaderStats.translated = Number.parseInt(prog[1], 10)
      shaderStats.total = Number.parseInt(prog[2], 10)
      changed = true
    }
    const progs = text.match(/programs\s+(\d+)\s+translated\s+of\s+(\d+)/i)
    if (progs) {
      shaderStats.translated = Number.parseInt(progs[1], 10)
      shaderStats.total = Number.parseInt(progs[2], 10)
      changed = true
    }
    const cachedKv = text.match(/(?:cached|cache\s*hits?)[=:\s]+(\d+)/i)
    if (cachedKv) {
      shaderStats.cached = Number.parseInt(cachedKv[1], 10)
      changed = true
    } else {
      const dups = text.match(/containers\s+\d+\s+\((\d+)\s+duplicates?\s+skipped\)/i)
      if (dups) {
        shaderStats.cached = Number.parseInt(dups[1], 10)
        changed = true
      }
    }
    const pipeKv = text.match(/pipelines[=:\s]+(\d+)/i)
    if (pipeKv) {
      shaderStats.pipelines = Number.parseInt(pipeKv[1], 10)
      changed = true
    } else {
      const dxilPipe = text.match(/(\d+)\s+pipelines\b/i)
      if (dxilPipe) {
        shaderPipelineSum += Number.parseInt(dxilPipe[1], 10)
        shaderStats.pipelines = shaderPipelineSum
        changed = true
      }
    }
    if (changed) updateShaderDrawer()
  }
}

/* ============================================================================
 * Chrome, Navigation & Live Indicator Updates
 * ============================================================================ */

function getPageTitleHtml(): string {
  if (tab === 'Setup') return esc(t('System'))
  if (tab === 'Console') return esc(t('Logs'))
  if (tab !== 'Play') return esc(t(tab))
  if (process?.active && process.kind === 'play') return 'Playing <b>BTA6</b>'
  if (process?.active && process.kind === 'shaders') return esc(t('Prepare Shaders'))
  if (!ready) return "Set up <b>Biza's Launcher</b>"
  return esc(t('Ready to play'))
}

function getTopbarSubtitle(): string {
  switch (tab) {
    case 'Play':
      return ready
        ? `Biza's Launcher v${boot?.appVersion ?? ''} · Quick settings save automatically and apply when BTA6 starts.`
        : "Launcher finds most things on its own. Choose your target folder and bta6.exe to play."
    case 'Setup':
      return 'Checks your PC for the usual causes of crashes and low FPS, and fixes them in one click.'
    case 'Saves':
      return 'Bring your story saves over safely. Existing BTA6 saves are backed up first, never deleted.'
    case 'Mods':
      return 'Manage Ultrawide 1:1, shader overrides and custom mods inside mods/.'
    case 'Settings':
      return 'Synced with settings.ini and the launcher config. Changes save automatically and apply next start.'
    case 'Runtimes': {
      const verified = packages.filter(p => p.status === 'Verified').length
      return runtimesChecked
        ? `${verified} / ${packages.length} verified · SHA-256`
        : 'Official D3D12 Agility SDK, AMD FSR & NVIDIA DLSS runtimes'
    }
    case 'Console':
      return `${logLines.length.toLocaleString()} lines captured`
  }
}

function updateTopbarLiveChip(): void {
  const chip = el('topbar-live-chip')
  if (!chip) return
  if (process?.active) {
    chip.hidden = false
    const label = el('topbar-live-label')
    if (label) {
      if (process.kind === 'play') {
        const elapsed = telemetry.startedAt ? formatDuration(Date.now() - telemetry.startedAt) : '00:00'
        const fpsPart = telemetry.fps != null ? ` · ${telemetry.fps.toFixed(0)} FPS` : ''
        label.textContent = `Running ${elapsed}${fpsPart}`
      } else if (process.kind === 'shaders') {
        const pct =
          process.done != null && process.total != null && process.total > 0
            ? ` ${Math.round((Math.min(process.done, process.total) / process.total) * 100)}%`
            : ''
        label.textContent = `Shaders${pct}`
      } else {
        label.textContent = 'NV Profile…'
      }
    }
  } else if (runtimeBusy) {
    chip.hidden = false
    const label = el('topbar-live-label')
    if (label) label.textContent = runtimeProgress?.message ? `Installing · ${runtimeProgress.message}` : 'Installing runtimes…'
  } else {
    chip.hidden = true
  }
}

function updatePaletteTrigger(): void {
  const active = detectActivePreset(config.theme)
  const custom = hasCustomTokenOverrides(config.theme)
  const preset = getPreset(active)
  const resolved = resolveEffectiveTokens(config.theme)
  const nameEl = el('palette-trigger-name')
  const swatchesEl = el('palette-trigger-swatches')
  if (nameEl) nameEl.textContent = custom ? `${preset.name} (Custom)` : preset.name
  if (swatchesEl) {
    swatchesEl.innerHTML = [resolved.bg, resolved.surface, resolved.accent]
      .map(c => `<span class="swatch-dot" style="background:${c}"></span>`)
      .join('')
  }
  for (const btn of document.querySelectorAll<HTMLButtonElement>('.theme-chip[data-preset]')) {
    btn.setAttribute('aria-pressed', String(btn.dataset.preset === active && !custom))
  }
}

function updateChrome(): void {
  for (const btn of document.querySelectorAll<HTMLButtonElement>('[data-tab]')) {
    const selected = btn.dataset.tab === tab
    btn.setAttribute('aria-selected', String(selected))
    btn.tabIndex = selected ? 0 : -1
  }

  const runtimesBadge = el('nav-badge-runtimes')
  if (runtimesBadge) {
    const missing = coreRuntimes().filter(p => p.status !== 'Verified').length
    if (!runtimesChecked || packages.length === 0 || missing === 0) {
      runtimesBadge.hidden = true
    } else {
      runtimesBadge.hidden = false
      runtimesBadge.textContent = String(missing)
    }
  }

  const consoleDot = el('nav-dot-console')
  if (consoleDot) consoleDot.hidden = !process?.active

  const statusDot = el('rail-status-dot')
  const statusText = el('rail-status-text')
  if (statusDot && statusText) {
    statusDot.className = 'dot'
    if (stopping) {
      statusDot.classList.add('warn')
      statusText.textContent = 'Stopping…'
    } else if (process?.active) {
      statusDot.classList.add('live')
      if (process.kind === 'play') {
        const elapsed = telemetry.startedAt ? formatDuration(Date.now() - telemetry.startedAt) : '00:00'
        statusText.textContent = `Running · ${elapsed}`
      } else if (process.kind === 'shaders') {
        const pct =
          process.done != null && process.total != null && process.total > 0
            ? ` · ${Math.round((Math.min(process.done, process.total) / process.total) * 100)}%`
            : ''
        statusText.textContent = `Shaders${pct}`
      } else {
        statusText.textContent = 'NV Profile…'
      }
    } else if (starting) {
      statusDot.classList.add('live')
      statusText.textContent = 'Starting…'
    } else if (updateInstalling) {
      statusDot.classList.add('live')
      statusText.textContent = 'Updating…'
    } else if (runtimeBusy) {
      statusDot.classList.add('live')
      statusText.textContent = 'Installing…'
    } else if (process?.failed) {
      statusDot.classList.add('danger')
      statusText.textContent = 'Last run failed'
    } else if (ready) {
      statusDot.classList.add('ok')
      statusText.textContent = 'Ready to play'
    } else {
      statusDot.classList.add('warn')
      statusText.textContent = 'Setup required'
    }
  }

  const titleEl = el('topbar-title')
  const metaEl = el('topbar-meta')
  if (titleEl) titleEl.innerHTML = getPageTitleHtml()
  if (metaEl) metaEl.textContent = getTopbarSubtitle()
  updateTopbarLiveChip()
  updatePaletteTrigger()

  const quickLaunch = el<HTMLButtonElement>('topbar-launch')
  if (quickLaunch) {
    const isRunning = !!process?.active
    const label = isRunning
      ? stopping
        ? process?.kind === 'play' ? t('Stopping…') : t('Canceling…')
        : process?.kind === 'play' ? t('Stop') : t('Cancel')
      : starting
        ? t('Starting…')
        : t('Play')
    quickLaunch.innerHTML = `${isRunning ? icons.stop : icons.play}<span>${esc(label)}</span>`
    quickLaunch.classList.toggle('is-running', isRunning)
    quickLaunch.disabled = stopping || starting || runtimeBusy || updateInstalling || (!isRunning && !ready)
    quickLaunch.title = !isRunning && !ready ? 'Finish setup on the Play page first' : ''
  }

  updateHeroButtons()
  updateShaderDrawer()
  updateSyncPill()
  drawUpdateUi()

  for (const btn of document.querySelectorAll<HTMLButtonElement>('[data-process]')) {
    btn.disabled = isBusyProcess() || runtimeBusy || updateInstalling || !config.paths.larpExe
  }
  for (const btn of document.querySelectorAll<HTMLButtonElement>('[data-runtime]')) {
    btn.disabled = isBusyProcess() || runtimeBusy || updateInstalling || btn.dataset.unavailable === 'true'
  }
  for (const btn of document.querySelectorAll<HTMLButtonElement>('[data-action="install-dlss-fg"]')) {
    btn.disabled = isBusyProcess() || runtimeBusy || updateInstalling || !config.paths.larpExe
  }
}

/* ============================================================================
 * Shared Control Renderers (Clean Flat Hairline Rows)
 * ============================================================================ */

function formatChoiceLabel(value: string): string {
  if (TITLE_CASE[value]) return TITLE_CASE[value]
  if (/^\d+x\d+$/.test(value)) return value.replace('x', '×')
  return value.charAt(0).toUpperCase() + value.slice(1)
}

function renderSegmentedHtml(
  kind: 'setting' | 'option',
  key: string,
  current: string,
  options: SegmentedOption[],
  disabled = false,
): string {
  return `<div class="segmented" role="radiogroup" aria-label="${esc(key)}">${options
    .map(opt => {
      const pressed = opt.matches ? opt.matches.includes(current) : current === opt.value
      const isDisabled = disabled || Boolean(opt.disabled)
      const titleAttr = opt.title ? ` title="${esc(opt.title)}"` : ''
      return `<button type="button" class="seg-btn" data-seg-kind="${kind}" data-seg-key="${esc(key)}" data-seg-value="${esc(opt.value)}" aria-pressed="${pressed}"${titleAttr}${isDisabled ? ' disabled' : ''}>${esc(t(opt.label))}</button>`
    })
    .join('')}</div>`
}

function formatSliderReadout(
  key: string,
  val: string,
): { text: string; isDefault: boolean; index: number; min: number; max: number; pct: number } {
  if (key === 'upscaler_sharpening') {
    const steps = ['off', '0.1', '0.2', '0.3', '0.4', '0.5', '0.6', '0.7', '0.8', '0.9', '1']
    if (val === 'default') return { text: 'Auto (0.1)', isDefault: true, index: 1, min: 0, max: 10, pct: 10 }
    if (val === 'off') return { text: 'Off', isDefault: false, index: 0, min: 0, max: 10, pct: 0 }
    const idx = Math.max(0, steps.indexOf(val))
    const numeric = Number.parseFloat(val)
    return {
      text: Number.isFinite(numeric) ? numeric.toFixed(1) : val,
      isDefault: false,
      index: idx,
      min: 0,
      max: 10,
      pct: (idx / 10) * 100,
    }
  }
  if (val === 'default') {
    return { text: 'Auto (2.40)', isDefault: true, index: 15, min: 0, max: 30, pct: 50 }
  }
  const num = Number.parseInt(val, 10)
  const clamped = Number.isFinite(num) ? Math.min(30, Math.max(0, num)) : 15
  const gammaVal = (clamped * 0.0533 + 1.6).toFixed(2)
  return {
    text: `${clamped} · ${gammaVal}γ`,
    isDefault: false,
    index: clamped,
    min: 0,
    max: 30,
    pct: (clamped / 30) * 100,
  }
}

function defaultResolutionLabel(): string {
  return isSeriesS()
    ? t('Default ({0} · {1})', '1920×1080', 'Series S')
    : t('Default ({0} · {1})', '3840×2160', 'Series X')
}

function renderResolutionSelectHtml(id: string): string {
  const resDef = definitions.get('resolution')
  const choices = resDef?.choices ?? ['1280x720', '1600x900', '1920x1080', '2560x1440', '3840x2160']
  const current = config.launch.resolution
  const opts: [string, string][] = [
    ['default', defaultResolutionLabel()],
    ...choices.map(c => [c, formatChoiceLabel(c)] as [string, string]),
  ]
  return `
    <div class="select-wrap">
      <select id="${id}" class="select-native" data-option="resolution">
        ${opts.map(([v, l]) => `<option value="${esc(v)}"${current === v ? ' selected' : ''}>${esc(l)}</option>`).join('')}
      </select>
      <span class="select-chevron">${icons.chevron}</span>
    </div>`
}

/** The game asserts at a native render size on Series S, so Native / DLAA is Series X only. */
function isSeriesS(): boolean {
  return config.launch.console === 'series-s'
}

/** A setting's choices as this console can take them. */
function choicesFor(key: string, choices: string[]): string[] {
  return key === 'upscaler_mode' && isSeriesS() ? choices.filter(c => c !== 'native') : choices
}

/** On Series S a saved Native / DLAA becomes Quality. */
function dropNativeOnSeriesS(): void {
  if (isSeriesS() && settingValue('upscaler_mode') === 'native') {
    saveTitleSetting('upscaler_mode', 'quality', 'Upscaler Mode (Native is Series X only)')
  }
}

function renderUpscalerModeSelectHtml(id: string, disabled = false): string {
  const def = definitions.get('upscaler_mode')
  const choices = choicesFor('upscaler_mode', def?.choices ?? ['native', 'ultra quality', 'quality', 'balanced', 'performance', 'ultra performance'])
  const current = settingValue('upscaler_mode')
  const opts: [string, string][] = [
    ['default', 'Auto'],
    ...choices.map(c => [c, formatChoiceLabel(c)] as [string, string]),
  ]
  return `
    <div class="select-wrap">
      <select id="${id}" class="select-native" data-setting="upscaler_mode"${disabled ? ' disabled' : ''}>
        ${opts.map(([v, l]) => `<option value="${esc(v)}"${current === v ? ' selected' : ''}>${esc(l)}</option>`).join('')}
      </select>
      <span class="select-chevron">${icons.chevron}</span>
    </div>`
}

/* ============================================================================
 * PLAY VIEW (First-Run 2-Step Setup OR Ready Quick-Launch + Quick Graphics)
 * ============================================================================ */

// The Play/Stop button lives in the footer (updateChrome); the Play page only shows live stats.
function updateHeroButtons(): void {
  updateHeroLiveReadout()
}

function updateHeroLiveReadout(): void {
  const box = el('hero-telemetry')
  if (!box) return
  const show = !!process?.active && process.kind === 'play'
  box.hidden = !show
  if (!show) return

  const elapsedEl = el('telemetry-elapsed')
  const fpsEl = el('telemetry-fps')
  const msEl = el('telemetry-ms')
  if (elapsedEl) {
    elapsedEl.textContent = telemetry.startedAt ? formatDuration(Date.now() - telemetry.startedAt) : '00:00'
  }
  if (fpsEl) {
    fpsEl.innerHTML = telemetry.fps != null ? `${telemetry.fps.toFixed(1)}<small>fps</small>` : '—'
  }
  if (msEl) {
    msEl.innerHTML = telemetry.frameMs != null ? `${telemetry.frameMs.toFixed(1)}<small>ms</small>` : '—'
  }
}

function updateShaderDrawer(): void {
  const drawer = el('shader-drawer')
  if (!drawer) return
  const show = !!process?.active && process.kind === 'shaders'
  drawer.hidden = !show
  if (!show || !process) return

  const msgEl = el('shader-msg')
  const pctEl = el('shader-pct')
  const track = el('shader-track')
  const fill = el('shader-fill')
  const cTrans = el('shader-c-translated')
  const cCached = el('shader-c-cached')
  const cPipes = el('shader-c-pipelines')
  const cElapsed = el('shader-c-elapsed')
  const cancelBtn = el<HTMLButtonElement>('shader-cancel')

  const done = process.done ?? shaderStats.translated
  const total = process.total ?? shaderStats.total
  const hasDeterminate = done != null && total != null && total > 0
  const pct = hasDeterminate ? Math.min(100, Math.round((Math.min(done, total) / total) * 100)) : null

  if (msgEl) {
    if (hasDeterminate) {
      msgEl.textContent = `Translating shaders · ${done.toLocaleString()} / ${total.toLocaleString()}`
    } else if (!process.message || /^preparing shaders$/i.test(process.message.trim()) || /^starting/i.test(process.message.trim())) {
      msgEl.textContent = 'Scanning game shader archives (~1–2 min on first pass)…'
    } else {
      msgEl.textContent = process.message
    }
  }
  if (cancelBtn) cancelBtn.disabled = stopping

  if (pctEl) pctEl.textContent = pct != null ? `${pct}%` : '…'
  if (track && fill) {
    track.classList.toggle('indeterminate', !hasDeterminate)
    fill.style.width = pct != null ? `${pct}%` : '34%'
  }

  if (cTrans) {
    cTrans.textContent =
      done != null && total != null ? `${done.toLocaleString()} / ${total.toLocaleString()}` : done != null ? done.toLocaleString() : '—'
  }
  if (cCached) cCached.textContent = shaderStats.cached != null ? shaderStats.cached.toLocaleString() : '—'
  if (cPipes) cPipes.textContent = shaderStats.pipelines != null ? shaderStats.pipelines.toLocaleString() : '—'
  if (cElapsed) {
    cElapsed.textContent = telemetry.startedAt ? formatDuration(Date.now() - telemetry.startedAt) : '00:00'
  }
}

function renderFirstRunSetup(): string {
  const step1Done = pathStates.gameDir.state === 'ok'
  const step2Done = pathStates.larpExe.state === 'ok'
  const extraIssue =
    pathStates.dataDir.state !== 'ok'
      ? `Data directory: ${pathStates.dataDir.detail}`
      : pathStates.cacheDir.state !== 'ok'
        ? `Cache directory: ${pathStates.cacheDir.detail}`
        : ''

  return `
    <section class="onboarding-card" aria-label="First-time setup">
      <ol class="setup-steps">
        <li class="setup-step ${step1Done ? 'done' : 'now'}">
          <span class="step-num">${step1Done ? icons.check : '1'}</span>
          <div class="step-copy">
            <strong>Choose your game folder</strong>
            <small class="${pathStates.gameDir.state === 'error' ? 'bad' : ''}">${esc(
              step1Done ? config.paths.gameDir : pathStates.gameDir.state === 'error' ? pathStates.gameDir.detail : 'Folder containing game_scarlett_master.exe',
            )}</small>
          </div>
          <button type="button" class="btn ${step1Done ? 'sm' : 'primary sm'}" data-pick="gameDir">
            ${icons.folder}<span>${step1Done ? 'Change' : 'Choose Folder'}</span>
          </button>
        </li>
        <li class="setup-step ${step2Done ? 'done' : step1Done ? 'now' : ''}">
          <span class="step-num">${step2Done ? icons.check : '2'}</span>
          <div class="step-copy">
            <strong>Locate bta6.exe</strong>
            <small class="${pathStates.larpExe.state === 'error' ? 'bad' : ''}">${esc(
              step2Done ? config.paths.larpExe : pathStates.larpExe.state === 'error' ? pathStates.larpExe.detail : 'Found automatically when placed beside the launcher',
            )}</small>
          </div>
          <button type="button" class="btn ${step2Done ? 'sm' : step1Done ? 'primary sm' : 'sm'}" data-pick="larpExe">
            ${icons.folder}<span>${step2Done ? 'Change' : 'Browse'}</span>
          </button>
        </li>
      </ol>
      ${
        extraIssue
          ? `<div class="setup-extra-issue">
              <span class="dot warn"></span>
              <span>${esc(extraIssue)}</span>
              <button type="button" class="link-btn" data-jump-settings="game">Fix in Game &amp; Paths</button>
            </div>`
          : ''
      }
    </section>`
}

function renderMfgBannerOnPlay(): string {
  if (!isNvidiaGpu()) return ''
  const stack = dlssFgStackState()
  const fgVal = settingValue('frame_generation')
  const fgActive = fgVal !== 'default' && fgVal !== 'off'
  const genVal = settingValue('frame_generator')
  const usingDlssFg = fgActive && genVal !== 'fsr' && genVal !== 'xess'

  if (!stack.checked) return ''

  if (stack.streamlineReady && stack.mfgReady) {
    const enabled = config.launch.useMfgUnlocker
    return `
      <div class="mfg-inline-bar">
        <div class="mfg-inline-info">
          <span class="dot ${enabled ? 'ok' : 'hollow'}"></span>
          <span>
            <strong>MFG-Unlocker v1.7.3</strong>
            <span class="mfg-inline-sub">${
              enabled
                ? usingDlssFg
                  ? 'Active · DLSS Frame Gen unlocked for RTX 20/30/40'
                  : 'Ready · unlocks DLSS Frame Gen (2×–4×) on RTX 20/30/40'
                : 'Installed but turned off'
            }</span>
          </span>
        </div>
        <div class="mfg-inline-actions">
          ${
            !usingDlssFg
              ? `<button type="button" class="btn sm" data-action="apply-rtx-fg-preset">Enable DLSS FG 2×</button>`
              : ''
          }
          <label class="switch" title="Toggle built-in MFG-Unlocker">
            <input type="checkbox" data-option="useMfgUnlocker"${enabled ? ' checked' : ''}>
            <span class="switch-track"></span>
          </label>
        </div>
      </div>`
  }

  return `
    <div class="mfg-inline-bar is-missing">
      <div class="mfg-inline-info">
        <span class="dot warn"></span>
        <span>
          <strong>Unlock Native DLSS Frame Generation</strong>
          <span class="mfg-inline-sub">Install Streamline + built-in MFG-Unlocker (RTX 20/30/40) — much cleaner than FSR FG.</span>
        </span>
      </div>
      <div class="mfg-inline-actions">
        <button type="button" class="btn sm primary" data-action="install-dlss-fg">
          ${icons.download}<span>Install &amp; Unlock</span>
        </button>
      </div>
    </div>`
}

let safeStartPending = false
let settingsAudit: SettingsAuditReport | null = null
let f10SyncBanner: { text: string; restartRequired: boolean } | null = null

function parseResolutionDims(res: string): [number, number] | null {
  const m = /^(\d+)\s*[xX]\s*(\d+)$/.exec(res.trim())
  if (!m) return null
  return [Number(m[1]), Number(m[2])]
}

function effectiveResolutionTier(): '1080p' | '1440p' | '4k' {
  const dims = parseResolutionDims(config?.launch?.resolution ?? '')
  if (!dims) return '1080p'
  const [w, h] = dims
  if (w >= 3840 || h >= 2160) return '4k'
  if (w >= 2560 || h >= 1440) return '1440p'
  return '1080p'
}

async function refreshSettingsAudit(): Promise<void> {
  if (!config?.paths?.dataDir) return
  try {
    settingsAudit = await invoke<SettingsAuditReport>('audit_settings_ini', {
      dataDir: config.paths.dataDir,
      console: config.launch.console,
      resolution: config.launch.resolution,
    })
    if (tab === 'Settings' && settingsTab === 'graphics') {
      refreshSettingsViewPreservingFocus()
    }
  } catch {
    settingsAudit = null
  }
}

async function syncFromInGameF10(): Promise<void> {
  if (!config?.paths?.dataDir) return
  try {
    const payload = await invoke<LauncherSyncPayload | null>('consume_launcher_sync', {
      dataDir: config.paths.dataDir,
    })
    if (payload) {
      let cfgChanged = false
      if (payload.resolution && payload.resolution !== config.launch.resolution) {
        config.launch.resolution = payload.resolution
        const dims = parseResolutionDims(payload.resolution)
        if (dims && (dims[0] >= 3840 || dims[1] >= 2160) && config.launch.console === 'series-s') {
          config.launch.console = 'series-x'
        }
        cfgChanged = true
      }
      if (cfgChanged) {
        await saveConfig('Sincronizado do F10')
      }
      const keysTxt = payload.restartKeys.length ? ` (${payload.restartKeys.join(', ')})` : ''
      f10SyncBanner = {
        text: payload.restartRequired
          ? `Alterações salvas pelo F10${keysTxt} sincronizadas com o Launcher — basta clicar em Jogar.`
          : 'Configurações atualizadas pelo menu F10 sincronizadas com o Launcher.',
        restartRequired: payload.restartRequired,
      }
    }
  } catch {
    // ignore optional sidecar read errors
  }
  await refreshSettings()
  await refreshSettingsAudit()
  if (tab === 'Play') updateQuickGraphics()
}

function renderF10SyncBannerOnPlay(): string {
  if (!f10SyncBanner) return ''
  return `
    <div class="mfg-inline-bar">
      <div class="mfg-inline-info">
        <span class="dot ok"></span>
        <span>
          <strong>Sincronizado com o F10 (Em Jogo)</strong>
          <span class="mfg-inline-sub">${esc(f10SyncBanner.text)}</span>
        </span>
      </div>
      <div class="mfg-inline-actions">
        <button type="button" class="btn sm ghost" data-action="dismiss-f10-sync">
          <span>OK</span>
        </button>
      </div>
    </div>`
}

function renderSettingsAuditBanner(): string {
  if (!settingsAudit || !settingsAudit.fixable) return ''
  const parts: string[] = []
  if (settingsAudit.duplicateKeys.length > 0) {
    parts.push(`Chaves duplicadas em settings.ini: ${settingsAudit.duplicateKeys.join(', ')}`)
  }
  parts.push(...settingsAudit.riskyIssues)
  return `
    <div class="callout" role="alert">
      <div class="callout-body">
        <span class="callout-icon">${icons.info}</span>
        <p class="callout-text">
          <strong>Guardião de Configurações (Zero Duplicação / Anti-Crash):</strong> ${esc(parts.join(' · '))}
        </p>
      </div>
      <div class="callout-actions">
        <button type="button" class="btn sm primary" data-action="sanitize-settings">Limpar &amp; Blindar (1 clique)</button>
      </div>
    </div>`
}

function renderSafeStartBannerOnPlay(): string {
  if (!safeStartPending) return ''
  const disabled = isBusyProcess() || updateInstalling
  return `
    <div class="mfg-inline-bar is-missing">
      <div class="mfg-inline-info">
        <span class="dot warn"></span>
        <span>
          <strong>Safe Start ativo (pós-reset de GPU)</strong>
          <span class="mfg-inline-sub">A próxima abertura rodará 1× com Frame Generation e Anti-Lag desativados; suas configs salvas continuam intactas.</span>
        </span>
      </div>
      <div class="mfg-inline-actions">
        <button type="button" class="btn sm primary" data-action="clear-safe-start"${disabled ? ' disabled' : ''}>
          <span>Usar minhas configs</span>
        </button>
      </div>
    </div>`
}

function renderXessBannerOnPlay(): string {
  if (!runtimesChecked) return ''
  const up = settingValue('upscaler')
  const fg = settingValue('frame_generation')
  const fgActive = fg !== 'default' && fg !== 'off'
  const gen = settingValue('frame_generator')
  const wantsXess = up === 'xess' || (fgActive && gen === 'xess')
  if (!wantsXess) return ''
  const missing = packages.some(pkg => pkg.id === 'xess' && pkg.status === 'Missing')
  if (!missing) return ''
  const unavailable = !config.paths.larpExe
  const disabled = unavailable || runtimeBusy || isBusyProcess() || updateInstalling
  return `
    <div class="mfg-inline-bar is-missing">
      <div class="mfg-inline-info">
        <span class="dot warn"></span>
        <span>
          <strong>Intel XeSS 3.0.2 Runtime Required</strong>
          <span class="mfg-inline-sub">Download verified Intel XeSS SR + Frame Gen + XeLL DLLs in one click.</span>
        </span>
      </div>
      <div class="mfg-inline-actions">
        <button type="button" class="btn sm primary" data-runtime="xess" data-unavailable="${unavailable}"${disabled ? ' disabled' : ''}>
          ${icons.download}<span>Install XeSS</span>
        </button>
      </div>
    </div>`
}

function detectQualityPresetId(): string {
  if (!qualityPresets.length) return 'default'
  for (const preset of qualityPresets) {
    const keys = Object.keys(preset.values)
    if (keys.length && keys.every(k => (values[k] ?? 'default') === preset.values[k])) {
      return preset.id
    }
  }
  const managedKeys = Object.keys(qualityPresets[0].values)
  const allDefault = managedKeys.every(k => !values[k] || values[k] === 'default')
  return allDefault ? 'default' : 'custom'
}

function renderWhenBadge(def: Definition): string {
  if (!def.when) return ''
  const [label, tip] =
    def.when === 'now'
      ? ['Ao vivo', 'Aplica imediatamente em jogo (F10) ou ao abrir']
      : def.when === 'reset'
        ? ['Reset frame', 'Reconstrói alvos do renderizador ao aplicar em jogo']
        : ['Requer reinício', 'Esta opção só entra em vigor ao reiniciar o jogo']
  return `<span class="when-badge when-${esc(def.when)}" title="${esc(tip)}">${esc(label)}</span>`
}

function renderImpactBadges(def: Definition): string {
  const imp = def.impact
  const whenHtml = renderWhenBadge(def)
  if (!imp) return whenHtml ? `<span class="impact-badges">${whenHtml}</span>` : ''
  const items: [string, string][] = [
    ['CPU', imp.cpu],
    ['GPU', imp.gpu],
    ['VRAM', imp.vram],
    ['RAM', imp.ram],
  ].filter(([, lvl]) => lvl && lvl !== 'none') as [string, string][]
  if (!items.length && !whenHtml) return ''
  const label = (lvl: string) =>
    lvl === 'very_high' ? 'VH' : lvl === 'high' ? 'H' : lvl === 'medium' ? 'M' : 'L'
  return `<span class="impact-badges" aria-label="Resource impact">${whenHtml}${items
    .map(
      ([res, lvl]) =>
        `<span class="impact-badge lvl-${esc(lvl)}" title="${esc(res)} impact: ${esc(lvl.replace('_', ' '))}">${esc(res)} ${label(lvl)}</span>`,
    )
    .join('')}</span>`
}

function renderQualityPresetBar(): string {
  if (!qualityPresets.length) return ''
  const active = detectQualityPresetId()
  const activeObj = qualityPresets.find(p => p.id === active)
  const desc = activeObj
    ? activeObj.description
    : active === 'custom'
      ? 'Perfil personalizado: você ajustou opções individuais abaixo. Escolha um preset para padronizar 50 alavancas reais do motor sem alterar resolução ou upscaler.'
      : 'Valores nativos do console. Escolha Low, Medium, High ou Ultra para escalonar CPU e GPU de forma real sem reduzir sua resolução.'
  const btns: [string, string][] = [
    ['default', 'Auto'],
    ...qualityPresets.map(p => [p.id, p.label] as [string, string]),
  ]
  return `
    <section class="preset-bar" aria-label="Quality Preset">
      <div class="preset-bar-head">
        <div class="preset-bar-copy">
          <div class="preset-bar-title">
            <span>Perfil de Qualidade Gráfica</span>
            <span class="preset-state-tag">${esc(active === 'custom' ? 'Personalizado' : active === 'default' ? 'Console Auto' : activeObj?.label ?? active)}</span>
          </div>
          <p class="preset-bar-desc">${esc(desc)}</p>
        </div>
        <div class="segmented" role="radiogroup" aria-label="Quality preset">
          ${btns
            .map(
              ([id, label]) =>
                `<button type="button" class="seg-btn" data-action="apply-quality-preset" data-quality-preset="${esc(id)}" aria-pressed="${active === id}">${esc(label)}</button>`,
            )
            .join('')}
        </div>
      </div>
    </section>`
}

function renderQuickGraphicsInner(): string {
  const up = settingValue('upscaler')
  const upMode = settingValue('upscaler_mode')
  const fg = settingValue('frame_generation')
  const fpsCap = settingValue('frame_rate')
  const res = config.launch.resolution === 'default' ? defaultResolutionLabel() : config.launch.resolution
  const consoleLabel = config.launch.console === 'series-x' ? 'Series X' : 'Series S'
  const presetId = detectQualityPresetId()
  const presetLabel =
    presetId === 'default'
      ? 'Console Auto'
      : presetId === 'custom'
        ? 'Personalizado'
        : presetId.charAt(0).toUpperCase() + presetId.slice(1)
  const upscalerText =
    up === 'off'
      ? 'Nativo (Off)'
      : `${displayToken(up === 'default' ? hardware?.recommendedUpscaler ?? 'fsr' : up)} · ${displayToken(upMode === 'default' ? 'performance' : upMode)}`

  const fgMult = safeStartPending ? 1 : fg === '2x' ? 2 : fg === '3x' ? 3 : fg === '4x' ? 4 : 1
  const nativeCapNum = fpsCap === 'default' || fpsCap === 'unlimited' ? NaN : Number(fpsCap)
  const capSummary =
    fpsCap === 'default'
      ? 'Auto'
      : fpsCap === 'unlimited'
        ? 'Ilimitado'
        : fgMult > 1 && Number.isFinite(nativeCapNum)
          ? `${nativeCapNum} Nativo (até ${nativeCapNum * fgMult})`
          : `${fpsCap} Nativo`
  const fgEffectiveText = safeStartPending
    ? 'FG Off (Safe Start 1×)'
    : `FG ${fg === 'default' ? 'Off' : displayToken(fg)}`
  const fgPillTitle = safeStartPending
    ? `Safe Start ativo pós-reset de GPU: esta abertura rodará sem Frame Generation (sua config salva continua ${fg === 'default' ? 'Off' : displayToken(fg)}). Clique em "Usar minhas configs" acima para reativar agora.`
    : ''

  return `
    ${renderSafeStartBannerOnPlay()}
    ${renderF10SyncBannerOnPlay()}
    <div class="play-summary-grid">
      <div class="play-summary-pill">
        <span class="play-pill-label">Console</span>
        <strong class="play-pill-val">${esc(consoleLabel)}</strong>
      </div>
      <div class="play-summary-pill">
        <span class="play-pill-label">Qualidade</span>
        <strong class="play-pill-val">${esc(presetLabel)}</strong>
      </div>
      <div class="play-summary-pill">
        <span class="play-pill-label">Resolução</span>
        <strong class="play-pill-val">${esc(res)}</strong>
      </div>
      <div class="play-summary-pill">
        <span class="play-pill-label">Upscaler</span>
        <strong class="play-pill-val">${esc(upscalerText)}</strong>
      </div>
      <div class="play-summary-pill"${fgPillTitle ? ` title="${esc(fgPillTitle)}"` : ''}>
        <span class="play-pill-label">Teto Nativo / FG</span>
        <strong class="play-pill-val"${safeStartPending ? ' style="color:#f59e0b;"' : ''}>${esc(capSummary)} · ${esc(fgEffectiveText)}</strong>
      </div>
      ${
        vramPreflight
          ? (() => {
              const freeGb = (vramPreflight.headroomMb / 1024).toFixed(2)
              const extGb = (vramPreflight.externalUsedMb / 1024).toFixed(2)
              const color =
                vramPreflight.status === 'critical'
                  ? '#ef4444'
                  : vramPreflight.status === 'tight'
                    ? '#f59e0b'
                    : '#10b981'
              const label =
                vramPreflight.status === 'critical'
                  ? `${freeGb} GB livre · Crítico`
                  : vramPreflight.status === 'tight'
                    ? `${freeGb} GB livre · Apertado`
                    : `${freeGb} GB livre · OK`
              const tip = `DXGI Local: ${vramPreflight.budgetMb} MB orçamento de ${vramPreflight.dedicatedMb} MB dedicados (~${extGb} GB em uso por Windows/apps externos). Use "Otimizar PC" para liberar VRAM.`
              return `<div class="play-summary-pill" title="${esc(tip)}">
        <span class="play-pill-label">VRAM Pré-Voo (DXGI)</span>
        <strong class="play-pill-val" style="color:${color};">${esc(label)}</strong>
      </div>`
            })()
          : ''
      }
    </div>
    <div class="play-quick-actions">
      <button type="button" class="btn sm btn-calibrate" data-action="apply-best-preset" title="Aplica perfil seguro otimizado para sua GPU e VRAM (FPS nativo, zero regressão)">
        ${icons.spark}<span>${esc(t('Auto-Calibrate PC'))}</span>
      </button>
      <button type="button" class="btn sm" data-action="open-optimizer" title="Reduz uso de VRAM/CPU de apps em segundo plano (WhatsApp, Wallpaper Engine, navegadores) de forma transparente e reversível">
        ${icons.setup}<span>Otimizar PC</span>
      </button>
      <button type="button" class="btn sm" data-jump-settings="graphics">
        ${icons.settings}<span>Ajustar Gráficos &amp; Presets</span>
      </button>
      <button type="button" class="btn sm ghost" data-action="snapshot-saves" title="Cria backup instantâneo dos seus saves em backups/saves/ sem sobrescrever nada">
        ${icons.folder}<span>Snapshot Save</span>
      </button>
      <button type="button" class="btn sm ghost" data-action="zip-logs" title="Gera um .zip sanitizado com logs, orçamento DXGI de VRAM e resumo de hitches (nada é enviado online)">
        ${icons.download}<span>Exportar Diagnóstico (.zip)</span>
      </button>
    </div>
    <div class="mfg-inline-bar" style="margin-top:10px;">
      <div class="mfg-inline-info">
        <span class="dot ${config.launch.autoOptimizeOnPlay ? 'ok' : 'hollow'}"></span>
        <span>
          <strong>Auto-Otimizar PC ao Jogar</strong>
          <span class="mfg-inline-sub">${
            config.launch.autoOptimizeOnPlay
              ? `Ativo · aplica EcoQoS em apps concorrentes ao iniciar${config.launch.closeOnPlay?.length ? ` + fecha ${config.launch.closeOnPlay.length} app(s) escolhido(s)` : ''} e restaura ao sair.`
              : 'Desativado · você ainda pode otimizar manualmente pelo botão Otimizar PC.'
          }</span>
        </span>
      </div>
      <div class="mfg-inline-actions" style="display:flex;align-items:center;gap:10px;">
        <label style="display:inline-flex;align-items:center;gap:6px;font-size:12px;color:var(--fg-muted);" title="Limita FPS automaticamente quando você dá Alt+Tab para esfriar a GPU (LARP_BG_CAP)">
          <span>Alt+Tab:</span>
          <select class="select-native" style="min-width:96px;padding:3px 8px;font-size:12px;" data-option="bgFpsCap">
            <option value="0"${!config.launch.bgFpsCap ? ' selected' : ''}>Livre</option>
            <option value="20"${config.launch.bgFpsCap === 20 ? ' selected' : ''}>20 FPS</option>
            <option value="30"${config.launch.bgFpsCap === 30 ? ' selected' : ''}>30 FPS</option>
          </select>
        </label>
        <label class="switch" title="Ativar/desativar otimização automática reversível ao clicar em Jogar">
          <input type="checkbox" data-option="autoOptimizeOnPlay"${config.launch.autoOptimizeOnPlay ? ' checked' : ''}>
          <span class="switch-track"></span>
        </label>
      </div>
    </div>
    ${renderXessBannerOnPlay()}
    ${renderMfgBannerOnPlay()}`
}

function updateQuickGraphics(): void {
  const host = el('quick-graphics-body')
  if (host) host.innerHTML = renderQuickGraphicsInner()
  updateChrome()
}

function renderFactsBarInner(): string {
  const gpuShort = compactGpuName(hardware?.gpu)
  const vram = hardware?.vramBytes != null ? formatBytes(hardware.vramBytes) : ''
  const gpuLine = vram ? `${gpuShort} · ${vram}` : gpuShort
  const gameName = config.paths.gameDir ? baseName(config.paths.gameDir) : 'Not set'
  const verifiedCount = coreRuntimes().filter(p => p.status === 'Verified').length
  const totalCount = coreRuntimes().length || CORE_RUNTIME_IDS.size
  const rtOk = runtimesChecked && verifiedCount === totalCount
  const rtLabel = !runtimesChecked
    ? 'Checking runtimes…'
    : rtOk
      ? `${verifiedCount}/${totalCount} runtimes verified`
      : `${totalCount - verifiedCount} runtime${totalCount - verifiedCount === 1 ? '' : 's'} missing`

  return `
    <span class="fact-item" title="${esc(hardware?.gpu ?? '')}">
      <span class="dot ok"></span>
      <span>${esc(gpuLine)}</span>
    </span>
    <button type="button" class="fact-item clickable" data-jump-settings="game" title="${esc(config.paths.gameDir)}">
      ${icons.folder}
      <span>${esc(gameName)}</span>
    </button>
    <button type="button" class="fact-item clickable" data-tab="Runtimes">
      <span class="dot ${!runtimesChecked ? 'hollow' : rtOk ? 'ok' : 'warn'}"></span>
      <span>${esc(rtLabel)}</span>
    </button>
    ${
      prefetchRunning
        ? `<span class="fact-item" title="Pré-aquecendo bta6.exe, shaders e cache de pipelines na Standby Cache do Windows (0 MB RAM privada)">
            <span class="dot live"></span>
            <span>Pré-aquecendo cache…</span>
          </span>`
        : prefetchReport && !prefetchReport.skippedReason && prefetchReport.filesTouched > 0
          ? `<span class="fact-item" title="Arquivos quentes pré-carregados no Standby Page Cache do Windows em ${prefetchReport.elapsedMs} ms (memória imediatamente liberável pelo SO)">
              <span class="dot ok"></span>
              <span>Cache Standby: ${prefetchReport.filesTouched} arqs · ${esc(formatBytes(prefetchReport.bytesWarmed))}</span>
            </span>`
          : ''
    }`
}

function updateFactsBar(): void {
  const bar = el('play-facts')
  if (bar) bar.innerHTML = renderFactsBarInner()
}

function renderPlay(): string {
  if (!ready) {
    return `
      <div class="play-stack">
        ${renderFirstRunSetup()}
        <footer class="facts-bar" id="play-facts">${renderFactsBarInner()}</footer>
      </div>`
  }

  return `
    <div class="play-stack">
      <section class="live-panel" id="hero-telemetry" aria-label="Live game stats" hidden>
        <div class="live-stat">
          <span class="live-stat-label">Frame rate</span>
          <span class="live-stat-val" id="telemetry-fps">—</span>
        </div>
        <div class="live-stat">
          <span class="live-stat-label">Frame time</span>
          <span class="live-stat-val" id="telemetry-ms">—</span>
        </div>
        <div class="live-stat">
          <span class="live-stat-label">Session</span>
          <span class="live-stat-val" id="telemetry-elapsed">00:00</span>
        </div>
      </section>
        <div class="shader-drawer" id="shader-drawer" aria-label="Shader preparation" hidden>
          <div class="shader-drawer-top">
            <div class="shader-drawer-title">
              <span class="dot live"></span>
              <span>Preparing Shaders</span>
              <span class="shader-drawer-msg" id="shader-msg">Starting…</span>
            </div>
            <div class="shader-drawer-right">
              <span class="shader-pct" id="shader-pct">…</span>
              <button type="button" class="btn sm" id="shader-cancel" data-action="stop-process">Cancel</button>
            </div>
          </div>
          <div class="progress-track indeterminate" id="shader-track" role="progressbar" aria-label="Shader preparation progress">
            <div class="progress-fill" id="shader-fill"></div>
          </div>
          <dl class="shader-counters">
            <div class="shader-counter"><dt>Translated</dt><dd id="shader-c-translated">—</dd></div>
            <div class="shader-counter"><dt>Cached</dt><dd id="shader-c-cached">—</dd></div>
            <div class="shader-counter"><dt>Pipelines</dt><dd id="shader-c-pipelines">—</dd></div>
            <div class="shader-counter"><dt>Elapsed</dt><dd id="shader-c-elapsed">00:00</dd></div>
          </dl>
        </div>

      <section class="quick-card" aria-label="Active profile and quick actions">
        <div class="section-head">
          <h2 class="section-title">Pronto para Jogar · Resumo Ativo</h2>
          <div class="quick-head-actions">
            <button type="button" class="link-btn" data-jump-settings="graphics">
              <span>${esc(t('All settings'))}</span>${icons.arrowRight}
            </button>
          </div>
        </div>
        <div id="quick-graphics-body">${renderQuickGraphicsInner()}</div>
      </section>

      <footer class="facts-bar" id="play-facts">${renderFactsBarInner()}</footer>
    </div>`
}

/* ============================================================================
 * SETTINGS VIEW (Downhill Revived Style: Clean Tabs, Flat Rows, Auto-Save)
 * ============================================================================ */

function renderTitleSettingRow(def: Definition): string {
  const isRes = def.launchOnly && def.key === 'resolution'
  const current = isRes ? config.launch.resolution : settingValue(def.key)
  const modified = isRes ? isLaunchModified('resolution') : isTitleModified(def.key)
  const dim = getFieldDimState(def.key)
  const id = 'setting-' + def.key
  const desc = dim.disabled && dim.offHint ? dim.offHint : friendlyDescriptions[def.key] ?? def.description

  let controlHtml = ''
  let cellClass = 'setting-control-cell'

  if (!isRes && (def.key === 'upscaler_sharpening' || def.key === 'gamma')) {
    const sl = formatSliderReadout(def.key, current)
    controlHtml = `
      <div class="slider-control">
        <input type="range" id="${id}" class="slider-input ${sl.isDefault ? 'is-default' : ''}"
          data-slider="${esc(def.key)}" min="${sl.min}" max="${sl.max}" step="1" value="${sl.index}"
          style="--fill:${sl.pct}%" aria-label="${esc(def.label)}"${dim.disabled ? ' disabled' : ''}>
        <span class="slider-readout ${sl.isDefault ? 'is-default' : ''}" id="slider-readout-${esc(def.key)}">${esc(sl.text)}</span>
      </div>`
  } else if (!isRes && segmentedTitleControls[def.key]) {
    const segOptions =
      def.key === 'frame_generation'
        ? frameGenerationOptions()
        : def.key === 'upscaler'
          ? upscalerOptions()
          : def.key === 'frame_generator'
            ? frameGeneratorOptions()
            : segmentedTitleControls[def.key]
    controlHtml = renderSegmentedHtml('setting', def.key, current, segOptions, dim.disabled)
  } else if (!isRes && isBinarySwitchDef(def)) {
    controlHtml = renderSegmentedHtml(
      'setting',
      def.key,
      current,
      [
        { value: 'default', label: 'Auto' },
        { value: 'off', label: 'Off' },
        { value: 'on', label: 'On' },
      ],
      dim.disabled,
    )
  } else {
    cellClass += ' wide'
    const defaultLabel = isRes
      ? defaultResolutionLabel()
      : def.defaultDetail
        ? `${t('Auto')} (${t(formatChoiceLabel(def.defaultDetail))})`
        : t('Auto')
    const opts: [string, string][] = [
      ['default', defaultLabel],
      ...choicesFor(def.key, def.choices).map(choice => [choice, t(formatChoiceLabel(choice))] as [string, string]),
    ]
    const attr = isRes ? 'data-option="resolution"' : `data-setting="${esc(def.key)}"`
    controlHtml = `
      <div class="select-wrap">
        <select id="${id}" class="select-native" ${attr}${dim.disabled ? ' disabled' : ''}>
          ${opts.map(([v, l]) => `<option value="${esc(v)}"${current === v ? ' selected' : ''}>${esc(l)}</option>`).join('')}
        </select>
        <span class="select-chevron">${icons.chevron}</span>
      </div>`
  }

  return `
    <div class="setting-row ${modified ? 'is-modified' : ''} ${dim.disabled ? 'is-dimmed' : ''}" data-row-key="${esc(def.key)}">
      <div class="setting-info">
        <div class="setting-label-row">
          <label class="setting-label" for="${id}">${esc(t(def.label))}</label>
          <span class="mod-dot" title="${esc(t('Modified from default'))}"></span>
          ${renderImpactBadges(def)}
        </div>
        <p class="setting-desc">${esc(t(desc))}</p>
      </div>
      <div class="${cellClass}">
        <button type="button" class="btn sm icon-only ghost revert-btn"
          data-revert-kind="${isRes ? 'option' : 'setting'}" data-revert-key="${esc(def.key)}"
          title="Reset ${esc(t(def.label))}" aria-label="Reset ${esc(t(def.label))}"${dim.disabled ? ' disabled' : ''}>${icons.revert}</button>
        ${controlHtml}
      </div>
    </div>`
}

function renderLaunchFieldRow(field: LaunchFieldMeta): string {
  const id = field.control === 'dll' ? 'path-mfgUnlocker' : 'option-' + field.key
  const val = config.launch[field.key]
  const modified = isLaunchModified(field.key)
  const dim = getFieldDimState(field.key)

  let desc = dim.disabled && dim.offHint ? dim.offHint : field.description
  let extraAction = ''

  if (field.key === 'useMfgUnlocker' && !dim.disabled) {
    const stack = dlssFgStackState()
    if (stack.checked) {
      if (stack.streamlineReady && stack.mfgReady) {
        desc = 'MFG-Unlocker v1.7.3 verified — unlocks native DLSS Frame Gen (2×–4×) on RTX 20/30/40.'
      } else {
        desc = 'Requires NVIDIA Streamline + MFG-Unlocker runtimes to unlock DLSS Frame Gen on RTX 20/30/40.'
        extraAction = `<button type="button" class="btn sm primary" data-action="install-dlss-fg">${icons.download}<span>Install</span></button>`
      }
    }
  }

  if (field.control === 'dll') {
    const strVal = String(val ?? '')
    return `
      <div class="setting-row is-path-row ${modified ? 'is-modified' : ''}" data-row-key="${esc(field.key)}">
        <div class="setting-path-head">
          <div class="setting-info">
            <div class="setting-label-row">
              <label class="setting-label" for="${id}">${esc(field.label)}</label>
              <span class="mod-dot" title="Modified from default"></span>
            </div>
            <p class="setting-desc">${esc(desc)}</p>
          </div>
          <button type="button" class="btn sm icon-only ghost revert-btn"
            data-revert-kind="option" data-revert-key="${esc(field.key)}"
            title="Clear ${esc(field.label)}" aria-label="Clear ${esc(field.label)}">${icons.revert}</button>
        </div>
        <div class="path-input-group">
          <input class="input" id="${id}" data-path="mfgUnlocker" spellcheck="false"
            value="${esc(strVal)}" placeholder="Auto · uses built-in mfg/MFGUnlocker.dll" title="${esc(strVal)}">
          ${strVal ? `<button type="button" class="btn sm icon-only ghost" data-clear-path="mfgUnlocker" title="Clear override" aria-label="Clear override">${icons.close}</button>` : ''}
          <button type="button" class="btn sm" data-pick="mfgUnlocker">${icons.folder}<span>Browse</span></button>
        </div>
      </div>`
  }

  let controlHtml = ''
  let cellClass = 'setting-control-cell'

  if (field.control === 'segmented' && field.choices) {
    controlHtml = renderSegmentedHtml(
      'option',
      field.key,
      String(val),
      field.choices.map(([v, l]) => ({ value: v, label: l })),
      dim.disabled,
    )
  } else if (field.control === 'select' && field.choices) {
    cellClass += ' wide'
    controlHtml = `
      <div class="select-wrap">
        <select id="${id}" class="select-native" data-option="${esc(field.key)}"${dim.disabled ? ' disabled' : ''}>
          ${field.choices.map(([v, l]) => `<option value="${esc(v)}"${String(val) === v ? ' selected' : ''}>${esc(t(l))}</option>`).join('')}
        </select>
        <span class="select-chevron">${icons.chevron}</span>
      </div>`
  } else if (field.control === 'toggle') {
    controlHtml = `
      ${extraAction}
      <label class="switch">
        <input id="${id}" type="checkbox" data-option="${esc(field.key)}"${val ? ' checked' : ''}${dim.disabled ? ' disabled' : ''}>
        <span class="switch-track"></span>
      </label>`
  } else {
    cellClass += ' num-cell'
    controlHtml = `
      <div class="num-wrap ${field.unit ? 'has-unit' : ''}">
        <input id="${id}" class="input" type="number" data-option="${esc(field.key)}"
          value="${val == null ? '' : esc(val)}"
          ${field.min != null ? `min="${field.min}"` : ''}
          ${field.max != null ? `max="${field.max}"` : ''}
          step="${field.control === 'integer' ? '1' : 'any'}"
          placeholder="${esc(t(field.placeholder ?? ''))}"${dim.disabled ? ' disabled' : ''}>
        ${field.unit ? `<span class="num-unit">${esc(field.unit)}</span>` : ''}
      </div>`
  }

  return `
    <div class="setting-row ${modified ? 'is-modified' : ''} ${dim.disabled ? 'is-dimmed' : ''}" data-row-key="${esc(field.key)}">
      <div class="setting-info">
        <div class="setting-label-row">
          <label class="setting-label" for="${id}">${esc(t(field.label))}</label>
          <span class="mod-dot" title="${esc(t('Modified from default'))}"></span>
        </div>
        <p class="setting-desc">${esc(t(desc))}</p>
      </div>
      <div class="${cellClass}">
        <button type="button" class="btn sm icon-only ghost revert-btn"
          data-revert-kind="option" data-revert-key="${esc(field.key)}"
          title="Reset ${esc(t(field.label))}" aria-label="Reset ${esc(t(field.label))}"${dim.disabled ? ' disabled' : ''}>${icons.revert}</button>
        ${controlHtml}
      </div>
    </div>`
}

function renderPathSettingRow(key: keyof Paths): string {
  const field = pathFields.find(f => f.key === key)!
  const val = config.paths[key]
  const st = pathStates[key]
  const dotCls = st.state === 'ok' ? 'ok' : st.state === 'optional' ? 'hollow' : 'warn'
  const stateCls = st.state === 'ok' ? 'ok' : st.state === 'optional' ? '' : 'warn'
  const clearBtn =
    field.optional && val
      ? `<button type="button" class="btn sm icon-only ghost" data-clear-path="${field.key}" title="Clear ${esc(field.label)}" aria-label="Clear ${esc(field.label)}">${icons.close}</button>`
      : ''

  return `
    <div class="setting-row is-path-row" data-path-row="${field.key}">
      <div class="setting-path-head">
        <div class="setting-info">
          <div class="setting-label-row">
            <span class="dot ${dotCls}" id="path-dot-${field.key}"></span>
            <label class="setting-label" for="path-${field.key}">${esc(field.label)}</label>
            <span class="path-state-inline ${stateCls}" id="path-state-${field.key}">${esc(st.detail)}</span>
          </div>
          <p class="setting-desc">${esc(field.help)}</p>
        </div>
      </div>
      <div class="path-input-group">
        <input class="input" id="path-${field.key}" data-path="${field.key}" spellcheck="false"
          value="${esc(val)}" placeholder="${esc(field.help)}" title="${esc(val)}">
        ${clearBtn}
        <button type="button" class="btn sm" data-pick="${field.key}">${icons.folder}<span>Browse</span></button>
      </div>
    </div>`
}

function renderFieldByKey(key: string): string {
  const def = definitions.get(key)
  if (def) return renderTitleSettingRow(def)
  const lf = launchFields.find(f => f.key === key)
  if (lf) return renderLaunchFieldRow(lf)
  return ''
}

function renderUpscalingCallout(): string {
  const nvidia = isNvidiaGpu()
  const stack = dlssFgStackState()

  if (!nvidia) {
    return `
      <div class="callout" role="note">
        <div class="callout-body">
          <span class="callout-icon">${icons.info}</span>
          <p class="callout-text">
            <strong>Recomendado para AMD / Intel:</strong> <strong>XeSS ou FSR Ultra Quality</strong> com nitidez 0.1, limite de <strong>60 FPS</strong> e perfil assimétrico de quarteirão inteiro (100% draw + grama 0.5). Frame Generation 2× (XeSS ou FSR) pode ser ativado após validar o FPS nativo.
          </p>
        </div>
        <div class="callout-actions">
          <button type="button" class="btn sm primary" data-action="apply-best-preset">Auto-Calibrar PC</button>
        </div>
      </div>`
  }

  const needsInstall = stack.checked && (!stack.streamlineReady || !stack.mfgReady)
  return `
    <div class="callout" role="note">
      <div class="callout-body">
        <span class="callout-icon">${icons.spark}</span>
        <p class="callout-text">
          <strong>Native DLSS Frame Gen (RTX 20/30/40/50):</strong> Built-in <strong>MFG-Unlocker v1.7.3</strong> unlocks NVIDIA Streamline DLSS Frame Generation (2×–4×) + Reflex with far cleaner image quality than FSR Frame Gen.
        </p>
      </div>
      <div class="callout-actions">
        ${
          needsInstall
            ? `<button type="button" class="btn sm primary" data-action="install-dlss-fg">${icons.download}<span>Install DLSS FG + MFG</span></button>`
            : ''
        }
        <button type="button" class="btn sm ${needsInstall ? '' : 'primary'}" data-action="apply-best-preset">Apply Best RTX Setup</button>
      </div>
    </div>`
}

function renderDlssRuntimeCallouts(): string {
  if (!runtimesChecked) return ''
  const dlssAvailable = !getFieldDimState('dlssInt8').disabled
  const fg = settingValue('frame_generation')
  const fgActive = fg !== 'default' && fg !== 'off'
  const wantsXess = settingValue('upscaler') === 'xess' || (fgActive && settingValue('frame_generator') === 'xess')
  const features = [
    { enabled: wantsXess, id: 'xess', label: 'Intel XeSS 3.0.2' },
    { enabled: dlssAvailable && settingValue('ray_reconstruction') === 'on', id: 'dlss-rr', label: 'DLSS Ray Reconstruction' },
    { enabled: dlssAvailable && config.launch.dlssInt8 !== 'off', id: 'dlss-int8', label: 'DLSS INT8 Accelerator' },
  ]
  const unavailable = !config.paths.larpExe
  const disabled = unavailable || runtimeBusy || isBusyProcess() || updateInstalling
  return features
    .filter(({ enabled, id }) => enabled && packages.some(pkg => pkg.id === id && pkg.status === 'Missing'))
    .map(({ id, label }) => `
      <div class="callout" role="note">
        <div class="callout-body">
          <span class="callout-icon">${icons.info}</span>
          <p class="callout-text">Install the <strong>${esc(label)}</strong> runtime to use this setting.</p>
        </div>
        <div class="callout-actions">
          <button type="button" class="btn sm primary" data-runtime="${esc(id)}" data-unavailable="${unavailable}"${disabled ? ' disabled' : ''}>
            ${icons.download}<span>Install ${esc(label)}</span>
          </button>
        </div>
      </div>`)
    .join('')
}

function formatKeyLabel(token: string): string {
  const map: Record<string, string> = {
    Mouse1: 'LMB',
    Mouse2: 'RMB',
    Mouse3: 'MMB',
    Mouse4: 'MB4',
    Mouse5: 'MB5',
    WheelUp: 'Wheel ↑',
    WheelDown: 'Wheel ↓',
    CapsLock: 'Caps',
    Backspace: 'Bksp',
    Left: '←',
    Up: '↑',
    Right: '→',
    Down: '↓',
  }
  if (map[token]) return map[token]
  if (/^0x[0-9a-f]{2}$/i.test(token)) {
    const code = Number.parseInt(token.slice(2), 16)
    if (code >= 0x70 && code <= 0x7b) return `F${code - 0x6f}`
    if (code >= 0x60 && code <= 0x69) return `Num${code - 0x60}`
    const vkNames: Record<number, string> = {
      0x14: 'Caps',
      0x21: 'PgUp',
      0x22: 'PgDn',
      0x23: 'End',
      0x24: 'Home',
      0x2d: 'Ins',
      0x2e: 'Del',
      0xa0: 'LShift',
      0xa1: 'RShift',
      0xa2: 'LCtrl',
      0xa3: 'RCtrl',
      0xa4: 'LAlt',
      0xa5: 'RAlt',
      0xba: ';',
      0xbb: '=',
      0xbc: ',',
      0xbd: '-',
      0xbe: '.',
      0xbf: '/',
      0xc0: '`',
      0xdb: '[',
      0xdc: '\\',
      0xdd: ']',
      0xde: "'",
    }
    if (vkNames[code]) return vkNames[code]
  }
  return token
}

function domKeyToToken(event: KeyboardEvent): string | null {
  const { code, key } = event
  if (/^Key([A-Z])$/.test(code)) return code.slice(3)
  if (/^Digit([0-9])$/.test(code)) return code.slice(5)
  if (key.length === 1 && /^[a-z0-9]$/i.test(key)) return key.toUpperCase()
  const named: Record<string, string> = {
    Backspace: 'Backspace',
    Tab: 'Tab',
    Enter: 'Enter',
    NumpadEnter: 'Enter',
    ShiftLeft: 'Shift',
    ShiftRight: 'Shift',
    ControlLeft: 'Ctrl',
    ControlRight: 'Ctrl',
    AltLeft: 'Alt',
    AltRight: 'Alt',
    CapsLock: 'CapsLock',
    Space: 'Space',
    ArrowLeft: 'Left',
    ArrowUp: 'Up',
    ArrowRight: 'Right',
    ArrowDown: 'Down',
  }
  if (named[code]) return named[code]
  if (/^F([1-9]|1[0-2])$/.test(code)) {
    return code
  }
  if (/^Numpad([0-9])$/.test(code)) {
    return 'Num' + code.slice(6)
  }
  const extraVk: Record<string, number> = {
    CapsLock: 0x14,
    PageUp: 0x21,
    PageDown: 0x22,
    End: 0x23,
    Home: 0x24,
    Insert: 0x2d,
    Delete: 0x2e,
    Semicolon: 0xba,
    Equal: 0xbb,
    Comma: 0xbc,
    Minus: 0xbd,
    Period: 0xbe,
    Slash: 0xbf,
    Backquote: 0xc0,
    BracketLeft: 0xdb,
    Backslash: 0xdc,
    BracketRight: 0xdd,
    Quote: 0xde,
  }
  if (extraVk[code] != null) {
    return '0x' + extraVk[code].toString(16).toUpperCase().padStart(2, '0')
  }
  return null
}

function mouseButtonToToken(button: number): string | null {
  switch (button) {
    case 0:
      return 'Mouse1'
    case 2:
      return 'Mouse2'
    case 1:
      return 'Mouse3'
    case 3:
      return 'Mouse4'
    case 4:
      return 'Mouse5'
    default:
      return null
  }
}

async function refreshBindings(notify = false): Promise<void> {
  bindingsLoading = true
  bindingsError = undefined
  try {
    const payload = await invoke<BindingsPayload>('load_bindings', {
      bindingsPath: config.paths.bindings,
      gameDir: config.paths.gameDir,
    })
    bindingsState = payload.bindings
    bindingsPath = payload.path
    bindingsExists = payload.exists
    if (notify) setNotice('Reloaded bindings.ini from disk.')
  } catch (error) {
    bindingsError = error instanceof Error ? error.message : String(error)
    if (notify) setNotice(error, true)
  } finally {
    bindingsLoading = false
    if (tab === 'Settings' && settingsTab === 'keybinds') drawSettingsTabContent()
  }
}

async function persistBindings(label = 'Saved'): Promise<void> {
  if (!bindingsState) return
  savingCount++
  updateSyncPill()
  try {
    const payload = await invoke<BindingsPayload>('save_bindings', {
      bindingsPath: config.paths.bindings,
      gameDir: config.paths.gameDir,
      bindings: bindingsState,
    })
    bindingsState = payload.bindings
    bindingsPath = payload.path
    bindingsExists = payload.exists
    bindingsError = undefined
    if (!config.paths.bindings && payload.path) {
      config.paths.bindings = payload.path
      await invoke<void>('save_config', { config })
    }
    flashSaved(label)
  } catch (error) {
    setNotice(error, true)
  } finally {
    savingCount = Math.max(0, savingCount - 1)
    updateSyncPill()
  }
}

function scheduleBindingsSave(label = 'Saved', delay = 180): void {
  window.clearTimeout(bindingsSaveTimer)
  bindingsSaveTimer = window.setTimeout(() => {
    void persistBindings(label)
  }, delay)
}

function actionContext(actionKey: string): string {
  for (const g of keybindGroups) {
    if (g.actions.some(a => a.key === actionKey)) return g.context
  }
  return 'combat'
}

function actionLabel(actionKey: string): string {
  for (const g of keybindGroups) {
    const hit = g.actions.find(a => a.key === actionKey)
    if (hit) return hit.label
  }
  return actionKey
}

function commitCapturedKey(token: string): void {
  if (!capturingBind || !bindingsState) return
  const { action, index } = capturingBind
  capturingBind = null
  const current = [...(bindingsState.keys[action] ?? [])]
  const previousToken = index !== null && index < current.length ? current[index] : null
  const existingIdx = current.findIndex(k => k.toLowerCase() === token.toLowerCase())
  if (index === null) {
    if (existingIdx === -1) current.push(token)
  } else {
    if (existingIdx !== -1 && existingIdx !== index) {
      current.splice(existingIdx, 1)
    }
    const targetIdx = Math.min(index, current.length)
    if (targetIdx < current.length) current[targetIdx] = token
    else current.push(token)
  }
  bindingsState.keys[action] = current

  // Detect same-context keybind conflicts for 1-click Dota 2 style Swap.
  const myCtx = actionContext(action)
  let conflictWith: string | null = null
  for (const g of keybindGroups) {
    if (g.context !== myCtx) continue
    for (const a of g.actions) {
      if (a.key === action) continue
      const list = bindingsState.keys[a.key] ?? []
      if (list.some(k => k.toLowerCase() === token.toLowerCase())) {
        conflictWith = a.key
        break
      }
    }
    if (conflictWith) break
  }
  keybindConflict = conflictWith
    ? { token, targetAction: action, otherAction: conflictWith, previousToken }
    : null

  drawSettingsTabContent()
  void persistBindings('Keybind saved')
}

function renderAppearanceSection(): string {
  const active = detectActivePreset(config.theme)
  const custom = hasCustomTokenOverrides(config.theme)
  const preset = getPreset(active)
  const resolved = resolveEffectiveTokens(config.theme)
  const chips = PALETTE_PRESETS.map(p => {
    const pressed = p.id === active && !custom
    return `<button type="button" class="theme-chip" data-preset="${p.id}" aria-pressed="${pressed}" title="${esc(p.tagline)}">
      <span class="theme-chip-dots" aria-hidden="true">
        <span style="background:${p.tokens.bg}"></span>
        <span style="background:${p.tokens.surface}"></span>
        <span style="background:${p.tokens.accent}"></span>
      </span>
      <span>${esc(p.name)}</span>
    </button>`
  }).join('')

  const currentLang = config.language ?? 'en'
  const langSelectHtml = `
    <div class="select-wrap">
      <select id="launcher-language" class="select-native" data-launcher-language="1">
        ${LAUNCHER_LANGUAGES.map(([code, label]) => `<option value="${esc(code)}"${currentLang === code ? ' selected' : ''}>${esc(label)}</option>`).join('')}
      </select>
      <span class="select-chevron">${icons.chevron}</span>
    </div>`

  return `
    <div class="adv-section">
      <h3 class="adv-section-title">${esc(t('Appearance & Language'))}</h3>
      <div class="flat-rows">
        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row">
              <label class="setting-label" for="launcher-language">${esc(t('Launcher Language'))}</label>
            </div>
            <p class="setting-desc">${esc(t("Changes the language of the Biza's Launcher interface."))}</p>
          </div>
          <div class="setting-control-cell wide">${langSelectHtml}</div>
        </div>
        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row">
              <span class="setting-label">${esc(t('Interface size'))}</span>
            </div>
            <p class="setting-desc">${esc(t('Auto grows the launcher with its window, so a maximized window on a big screen gets bigger text and controls.'))}</p>
          </div>
          <div class="setting-control-cell">${renderUiScaleControl()}</div>
        </div>
        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row">
              <span class="setting-label">${esc(t('Color Theme'))}</span>
            </div>
            <p class="setting-desc">${esc(t("Applies to Biza's Launcher and all in-game overlays (F9 performance HUD, F10 menu, pipeline progress). Default: Biza's Sovereign."))}</p>
          </div>
          <div class="setting-control-cell">
            <div class="theme-presets-inline">${chips}</div>
          </div>
        </div>
        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row">
              <span class="setting-label">${esc(t('Palette Studio'))}</span>
            </div>
            <p class="setting-desc">${esc(t('Fine-tune individual background, surface, text, and accent colors for both launcher and overlays.'))}</p>
          </div>
          <div class="setting-control-cell">
            <button type="button" class="palette-trigger" id="palette-trigger"
              data-action="open-palette" aria-haspopup="dialog" aria-expanded="${paletteOpen}" aria-controls="palette-drawer">
              <span class="swatch-trio" id="palette-trigger-swatches" aria-hidden="true">
                ${[resolved.bg, resolved.surface, resolved.accent].map(c => `<span class="swatch-dot" style="background:${c}"></span>`).join('')}
              </span>
              <span id="palette-trigger-name">${esc(custom ? `${preset.name} (Custom)` : preset.name)}</span>
            </button>
          </div>
        </div>
      </div>
    </div>`
}

function renderKeybindsTab(): string {
  if (bindingsLoading && !bindingsState) {
    return `<div class="empty-state">Loading bindings.ini…</div>`
  }
  if (!bindingsState) {
    return `<div class="empty-state">${esc(bindingsError || 'Could not load bindings.ini.')}
      <div style="margin-top:10px"><button type="button" class="btn sm" data-action="reload-bindings">${icons.refresh}<span>Retry</span></button></div>
    </div>`
  }
  const b = bindingsState
  const aimSliderPct = Math.max(0, Math.min(100, ((b.aimSensitivity - 0.0001) / (0.01 - 0.0001)) * 100))
  const stickSliderPct = Math.max(0, Math.min(100, ((b.sensitivity - 0.01) / (0.5 - 0.01)) * 100))
  const scalePct = (v: number) => Math.max(0, Math.min(100, ((v - 0.2) / (3.0 - 0.2)) * 100))
  const q = keybindSearch.trim().toLowerCase()

  const groupsHtml = keybindGroups
    .filter(group => q.length > 0 || keybindContext === 'all' || group.context === keybindContext)
    .map(group => {
      const visibleActions = group.actions.filter(action => {
        if (!q) return true
        const bound = (b.keys[action.key] ?? []).join(' ')
        return `${group.title} ${action.key} ${action.label} ${action.description} ${bound}`.toLowerCase().includes(q)
      })
      if (!visibleActions.length) return ''
      const rowsHtml = visibleActions
        .map(action => {
          const bound = b.keys[action.key] ?? []
          const isCapturingHere = capturingBind?.action === action.key
          const pillsHtml = bound
            .map((token, idx) => {
              if (isCapturingHere && capturingBind?.index === idx) {
                return `<span class="kb-capture-box">
                  <span class="kb-capture-prompt">Press key / mouse…</span>
                  <button type="button" class="btn sm ghost" data-kb-bind-esc="1" title="Bind Escape key">Esc</button>
                  <button type="button" class="btn sm ghost" data-kb-cancel="1">Cancel</button>
                </span>`
              }
              return `<span class="kb-pill">
                <button type="button" class="kb-pill-key" data-kb-capture="${esc(action.key)}" data-kb-index="${idx}" title="Click to rebind (${esc(token)})">${esc(formatKeyLabel(token))}</button>
                <button type="button" class="kb-pill-remove" data-kb-remove="${esc(action.key)}" data-kb-index="${idx}" aria-label="Remove ${esc(token)} from ${esc(action.label)}">${icons.close}</button>
              </span>`
            })
            .join('')

          const addCaptureHtml =
            isCapturingHere && capturingBind?.index === null
              ? `<span class="kb-capture-box">
                  <span class="kb-capture-prompt">Press key / mouse…</span>
                  <button type="button" class="btn sm ghost" data-kb-bind-esc="1" title="Bind Escape key">Esc</button>
                  <button type="button" class="btn sm ghost" data-kb-cancel="1">Cancel</button>
                </span>`
              : `<button type="button" class="kb-add-btn" data-kb-capture="${esc(action.key)}">${bound.length === 0 ? '+ Primária' : bound.length === 1 ? '+ Alternativa' : '+ Extra'}</button>`

          const promptPreviewHtml =
            bound.length > 0
              ? `<span class="kb-pad-tag" title="Preview ao vivo na tela">${esc(
                  (b.showAltPrompt ?? true) && bound.length > 1
                    ? `Tela: ${formatKeyLabel(bound[0])} / ${formatKeyLabel(bound[1])}`
                    : `Tela: ${formatKeyLabel(bound[0])}`,
                )}</span>`
              : ''

          return `
            <div class="setting-row">
              <div class="setting-info">
                <div class="setting-label-row">
                  <span class="setting-label">${esc(action.label)}</span>
                  <span class="kb-pad-tag">${esc(action.pad)}</span>
                  ${promptPreviewHtml}
                </div>
                <p class="setting-desc">${esc(action.description)}</p>
              </div>
              <div class="setting-control-cell">
                <div class="kb-pills">${pillsHtml}${addCaptureHtml}</div>
                <button type="button" class="btn sm icon-only ghost" data-kb-clear="${esc(action.key)}" title="Unbind ${esc(action.label)}" aria-label="Unbind ${esc(action.label)}">${icons.revert}</button>
              </div>
            </div>`
        })
        .join('')

      if (group.collapsible && !q) {
        return `
          <details class="card adv-disclosure" id="kb-look-disclosure"${lookKeysOpen ? ' open' : ''}>
            <summary>
              <span class="card-head-left">
                <span class="card-title">${esc(group.title)}</span>
                <span class="card-subtitle">Hold Alt + mouse or use I/J/K/L for 360° minigames (hotwiring, lockpicking, fishing)</span>
              </span>
              <span class="chevron">${icons.chevron}</span>
            </summary>
            <div class="flat-rows inset">${rowsHtml}</div>
          </details>`
      }

      return `
        <div class="adv-section">
          <h3 class="adv-section-title">${esc(group.title)}</h3>
          <div class="flat-rows">${rowsHtml}</div>
        </div>`
    })
    .join('')

  const conflictBanner = keybindConflict
    ? `<div class="callout" role="alert">
        <div class="callout-body">
          <span class="callout-icon">${icons.info}</span>
          <span class="callout-text"><strong>Conflito detectado:</strong> <code>${esc(formatKeyLabel(keybindConflict.token))}</code> já está em uso por <strong>${esc(actionLabel(keybindConflict.otherAction))}</strong> no mesmo contexto.</span>
        </div>
        <div class="callout-actions">
          <button type="button" class="btn sm primary" data-action="kb-swap-conflict">Trocar (Swap)</button>
          <button type="button" class="btn sm ghost" data-action="kb-dismiss-conflict">Manter ambos</button>
        </div>
      </div>`
    : ''

  const contextBar = `
    <div class="adv-search-row" style="margin-bottom:10px">
      <div class="segmented" role="tablist" aria-label="Keybind context filter">
        ${keybindContextTabs
          .map(
            item =>
              `<button type="button" class="seg-btn" data-kb-context="${item.id}" aria-pressed="${keybindContext === item.id}">${esc(item.label)}</button>`,
          )
          .join('')}
      </div>
      <div class="search-wrap" style="max-width:260px">
        <span class="search-icon">${icons.search}</span>
        <input type="text" class="input" id="kb-search" value="${esc(keybindSearch)}" placeholder="Filtrar ações ou teclas…" autocomplete="off" spellcheck="false" aria-label="Filter keybinds">
      </div>
    </div>`

  return `
    <div class="kb-toolbar">
      <div class="kb-toolbar-meta">
        <span class="kb-toolbar-path" title="${esc(bindingsPath)}">${esc(bindingsPath || 'bindings.ini')}${bindingsExists ? '' : ' (will be created on edit)'}</span>
        <span class="kb-toolbar-hint">Click any binding to rebind with keyboard, mouse buttons (LMB–MB5), or scroll wheel. Esc cancels capture.</span>
      </div>
      <button type="button" class="btn sm ghost" data-action="reload-bindings" title="Reload bindings.ini from disk">
        ${icons.refresh}<span>Reload</span>
      </button>
    </div>

    <div class="callout">
      <div class="callout-body">
        <span class="callout-icon">${icons.info}</span>
        <span class="callout-text"><strong>In-game preset: Classic.</strong> Make sure the title's in-game controller scheme (<strong>Pause → Settings → Controls</strong>) is set to <strong>Classic</strong> so <strong>Shift</strong> sprints, <strong>Ctrl</strong> crouches, <strong>Space</strong> jumps, and PC key prompts match your bindings.</span>
      </div>
    </div>

    <div class="adv-section">
      <h3 class="adv-section-title">DualSense Controller</h3>
      <div class="flat-rows">${dualsenseFields.map(renderFieldByKey).join('')}</div>
    </div>

    <div class="adv-section">
      <h3 class="adv-section-title">Mouse, Aim &amp; Sprint</h3>
      <div class="flat-rows">
        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Native 1:1 Mouse Aim</span></div>
            <p class="setting-desc">Hooks the game camera for raw 1:1 mouse input without stick acceleration.</p>
          </div>
          <div class="setting-control-cell">
            <label class="switch">
              <input type="checkbox" data-kb-bool="nativeAim"${b.nativeAim ? ' checked' : ''}>
              <span class="switch-track"></span>
            </label>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">1:1 Aim Sensitivity</span></div>
            <p class="setting-desc">Radians per mouse count when Native 1:1 Aim is enabled (default 0.0015).</p>
          </div>
          <div class="setting-control-cell">
            <div class="kb-sens-control">
              <input type="range" class="range" data-kb-range="aimSensitivity" min="0.0001" max="0.01" step="0.0001"
                value="${Math.min(0.01, Math.max(0.0001, b.aimSensitivity))}" style="--fill:${aimSliderPct}%">
              <input type="number" class="input num" data-kb-num="aimSensitivity" min="0.00005" max="0.05" step="0.0001"
                value="${b.aimSensitivity}">
            </div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">ADS Aim Scale</span></div>
            <p class="setting-desc">Multiplier applied while aiming down sights / zoomed (default 1.0×).</p>
          </div>
          <div class="setting-control-cell">
            <div class="kb-sens-control">
              <input type="range" class="range" data-kb-range="aimAdsScale" min="0.2" max="3.0" step="0.05"
                value="${b.aimAdsScale ?? 1.0}" style="--fill:${scalePct(b.aimAdsScale ?? 1.0)}%">
              <input type="number" class="input num" data-kb-num="aimAdsScale" min="0.2" max="3.0" step="0.05"
                value="${b.aimAdsScale ?? 1.0}">
            </div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Vehicle Sensitivity Scale</span></div>
            <p class="setting-desc">Multiplier applied to mouse look inside cars, boats and aircraft (default 1.0×).</p>
          </div>
          <div class="setting-control-cell">
            <div class="kb-sens-control">
              <input type="range" class="range" data-kb-range="vehicleSensScale" min="0.2" max="3.0" step="0.05"
                value="${b.vehicleSensScale ?? 1.0}" style="--fill:${scalePct(b.vehicleSensScale ?? 1.0)}%">
              <input type="number" class="input num" data-kb-num="vehicleSensScale" min="0.2" max="3.0" step="0.05"
                value="${b.vehicleSensScale ?? 1.0}">
            </div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">First-Person Sensitivity Scale</span></div>
            <p class="setting-desc">Multiplier applied when first-person view (F7) is active (default 1.0×).</p>
          </div>
          <div class="setting-control-cell">
            <div class="kb-sens-control">
              <input type="range" class="range" data-kb-range="firstPersonSensScale" min="0.2" max="3.0" step="0.05"
                value="${b.firstPersonSensScale ?? 1.0}" style="--fill:${scalePct(b.firstPersonSensScale ?? 1.0)}%">
              <input type="number" class="input num" data-kb-num="firstPersonSensScale" min="0.2" max="3.0" step="0.05"
                value="${b.firstPersonSensScale ?? 1.0}">
            </div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Aim Trigger Mode</span></div>
            <p class="setting-desc">Hold RMB to aim (classic) or click once to Toggle aim on foot.</p>
          </div>
          <div class="setting-control-cell">
            <div class="segmented" role="radiogroup" aria-label="Aim Mode">${holdToggleOptions
              .map(
                opt =>
                  `<button type="button" class="seg-btn" data-kb-aim-mode="${esc(opt.value)}" aria-pressed="${(b.aimMode ?? 'hold') === opt.value}">${esc(opt.label)}</button>`,
              )
              .join('')}</div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Crouch Trigger Mode</span></div>
            <p class="setting-desc">Hold Ctrl to crouch or click once to Toggle crouch on foot.</p>
          </div>
          <div class="setting-control-cell">
            <div class="segmented" role="radiogroup" aria-label="Crouch Mode">${holdToggleOptions
              .map(
                opt =>
                  `<button type="button" class="seg-btn" data-kb-crouch-mode="${esc(opt.value)}" aria-pressed="${(b.crouchMode ?? 'hold') === opt.value}">${esc(opt.label)}</button>`,
              )
              .join('')}</div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Stick Look Sensitivity</span></div>
            <p class="setting-desc">Fallback right-stick deflection per pixel when Native Aim is off or in weapon wheel (default 0.135).</p>
          </div>
          <div class="setting-control-cell">
            <div class="kb-sens-control">
              <input type="range" class="range" data-kb-range="sensitivity" min="0.01" max="0.5" step="0.005"
                value="${Math.min(0.5, Math.max(0.01, b.sensitivity))}" style="--fill:${stickSliderPct}%">
              <input type="number" class="input num" data-kb-num="sensitivity" min="0.005" max="5" step="0.005"
                value="${b.sensitivity}">
            </div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Invert Y-Axis</span></div>
            <p class="setting-desc">Swaps vertical up and down look direction for 1:1 mouse aim.</p>
          </div>
          <div class="setting-control-cell">
            <label class="switch">
              <input type="checkbox" data-kb-bool="invertY"${b.invertY ? ' checked' : ''}>
              <span class="switch-track"></span>
            </label>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Menu &amp; Map Mouse Cursor</span></div>
            <p class="setting-desc">Enables hover selection, left/right click, wheel scroll, and map dragging with the mouse.</p>
          </div>
          <div class="setting-control-cell">
            <label class="switch">
              <input type="checkbox" data-kb-bool="menuMouse"${b.menuMouse ? ' checked' : ''}>
              <span class="switch-track"></span>
            </label>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">WASD navega Celular &amp; Menus</span></div>
            <p class="setting-desc">Permite usar W/A/S/D como setas direcionais ao pegar o celular na mão, abrir painéis internos, menus do jogo e F10.</p>
          </div>
          <div class="setting-control-cell">
            <label class="switch">
              <input type="checkbox" data-kb-bool="wasdMenuNav"${(b.wasdMenuNav ?? true) ? ' checked' : ''}>
              <span class="switch-track"></span>
            </label>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Shift confirma no Carro &amp; Celular</span></div>
            <p class="setting-desc">Auto: libera Shift para aceitar troca de equipamento / ações no celular dentro do carro sem puxar freio em movimento.</p>
          </div>
          <div class="setting-control-cell">
            <div class="segmented" role="radiogroup" aria-label="Vehicle Shift Confirm">${vehicleShiftConfirmOptions
              .map(
                opt =>
                  `<button type="button" class="seg-btn" data-kb-shift-confirm="${esc(opt.value)}" aria-pressed="${(b.vehicleShiftConfirm ?? 'auto') === opt.value}">${esc(opt.label)}</button>`,
              )
              .join('')}</div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Botões Laterais do Mouse (M4/M5) em Menus &amp; Celular</span></div>
            <p class="setting-desc">Define Mouse4/Mouse5 para Confirmar/Voltar em menus, mapa e celular, trocar abas (LB/RB), ou seguir seus binds.</p>
          </div>
          <div class="setting-control-cell">
            <div class="segmented" role="radiogroup" aria-label="Menu Side Buttons">${menuSideButtonsOptions
              .map(
                opt =>
                  `<button type="button" class="seg-btn" data-kb-side-buttons="${esc(opt.value)}" aria-pressed="${(b.menuSideButtons ?? 'confirm') === opt.value}">${esc(opt.label)}</button>`,
              )
              .join('')}</div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Exibir Tecla Alternativa nos Prompts da Tela</span></div>
            <p class="setting-desc">Mostra Primária + Alternativa empilhadas nos botões exibidos na tela (ex.: Shift / ↵, Q / M5) e atualiza ao vivo ao editar.</p>
          </div>
          <div class="setting-control-cell">
            <label class="switch">
              <input type="checkbox" data-kb-bool="showAltPrompt"${(b.showAltPrompt ?? true) ? ' checked' : ''}>
              <span class="switch-track"></span>
            </label>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Tempo de Segurar vs Toque Rápido (Hold Threshold)</span></div>
            <p class="setting-desc">Duração em milissegundos para diferenciar toque rápido (Tap) de segurar (Hold) nas ações inteligentes (padrão 280 ms).</p>
          </div>
          <div class="setting-control-cell">
            <div class="kb-sens-control">
              <input type="range" class="range" data-kb-range="holdThresholdMs" min="150" max="700" step="10"
                value="${Math.min(700, Math.max(150, b.holdThresholdMs ?? 280))}" style="--fill:${Math.max(0, Math.min(100, (((b.holdThresholdMs ?? 280) - 150) / (700 - 150)) * 100))}%">
              <input type="number" class="input num" data-kb-num="holdThresholdMs" min="150" max="700" step="10"
                value="${b.holdThresholdMs ?? 280}">
            </div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">On-Screen Button Prompts</span></div>
            <p class="setting-desc">Shows PC keyboard key caps matching your bindings.ini, PlayStation symbols, or Xbox icons (applies on next launch).</p>
          </div>
          <div class="setting-control-cell">
            <div class="segmented" role="radiogroup" aria-label="Button Prompts">${promptStyleOptions
              .map(
                opt =>
                  `<button type="button" class="seg-btn" data-kb-prompts="${esc(opt.value)}" aria-pressed="${b.prompts === opt.value}">${esc(opt.label)}</button>`,
              )
              .join('')}</div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Native PC Actions</span></div>
            <p class="setting-desc">Hooks the title's native control system for H headlights, G quick-throw, X shoulder swap, Ctrl dive, RMB drive-by aim, and 0 ms minigame detection.</p>
          </div>
          <div class="setting-control-cell">
            <label class="switch">
              <input type="checkbox" data-kb-bool="nativeActions"${b.nativeActions ? ' checked' : ''}>
              <span class="switch-track"></span>
            </label>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Scroll-Wheel Weapon Switch</span></div>
            <p class="setting-desc">Scroll wheel cycles weapons on foot and items inside the Weapon Wheel (Map zoom and Menus unaffected).</p>
          </div>
          <div class="setting-control-cell">
            <label class="switch">
              <input type="checkbox" data-kb-bool="wheelWeaponSwitch"${b.wheelWeaponSwitch ? ' checked' : ''}>
              <span class="switch-track"></span>
            </label>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Per-Seat Keyboard Driving &amp; Aircraft</span></div>
            <p class="setting-desc">W/S gas &amp; brake, Space handbrake (cars) / boat jump (boats) / Auto Drive (Cinematic), Q/E aircraft yaw. F5 toggles off live.</p>
          </div>
          <div class="setting-control-cell">
            <label class="switch">
              <input type="checkbox" data-kb-bool="keyboardDriving"${b.keyboardDriving ? ' checked' : ''}>
              <span class="switch-track"></span>
            </label>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Vehicle Camera Auto-Center</span></div>
            <p class="setting-desc">Auto holds the camera free for 1.5s after mouse motion (GTA V PC feel). F8 cycles live in-game.</p>
          </div>
          <div class="setting-control-cell">
            <div class="segmented" role="radiogroup" aria-label="Vehicle Camera Auto-Center">${autoCenterOptions
              .map(
                opt =>
                  `<button type="button" class="seg-btn" data-kb-autocenter="${esc(opt.value)}" aria-pressed="${b.vehicleAutoCenter === opt.value}">${esc(opt.label)}</button>`,
              )
              .join('')}</div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Sprint Mode</span></div>
            <p class="setting-desc">Only used if you bind an extra Auto-Sprint key (Shift already sprints on Classic via A).</p>
          </div>
          <div class="setting-control-cell">
            <div class="segmented" role="radiogroup" aria-label="Sprint Mode">${sprintModeOptions
              .map(
                opt =>
                  `<button type="button" class="seg-btn" data-kb-sprint="${esc(opt.value)}" aria-pressed="${b.sprintMode === opt.value}">${esc(opt.label)}</button>`,
              )
              .join('')}</div>
          </div>
        </div>
      </div>
    </div>

    ${conflictBanner}
    ${contextBar}
    ${groupsHtml || `<div class="empty-state">Nenhuma ação encontrada para “${esc(keybindSearch.trim())}”.</div>`}`
}

function drawSettingsTabContent(): void {
  const host = el('settings-content')
  if (!host) return

  // Update underline tabs active state
  for (const btn of document.querySelectorAll<HTMLButtonElement>('[data-settings-tab]')) {
    const active = btn.dataset.settingsTab === settingsTab
    btn.setAttribute('aria-selected', String(active))
  }

  // Update Reset Tab button label/visibility
  const resetBtn = el<HTMLButtonElement>('reset-tab-btn')
  if (resetBtn) {
    resetBtn.hidden = settingsTab === 'game'
  }

  if (settingsTab === 'graphics') {
    host.innerHTML = `
      ${renderSettingsAuditBanner()}
      ${renderQualityPresetBar()}
      <div class="flat-rows">${graphicsTabFields.map(renderFieldByKey).join('')}</div>
      <div class="adv-section">
        <h3 class="adv-section-title">${esc(t('Qualidade Visual (Alto Impacto GPU / VRAM)'))}</h3>
        <div class="flat-rows">${qualityManualFields.map(renderFieldByKey).join('')}</div>
      </div>
      <div class="adv-section">
        <h3 class="adv-section-title">${esc(t('World & Performance'))}</h3>
        <div class="flat-rows">${worldFields.map(renderFieldByKey).join('')}</div>
      </div>
      <div class="adv-section">
        <h3 class="adv-section-title">${esc(t('Post-Processing & Screen Effects'))}</h3>
        <div class="flat-rows">${postfxFields.map(renderFieldByKey).join('')}</div>
      </div>`
    return
  }

  if (settingsTab === 'upscaling') {
    if (!visualTuning && !visualTuningLoading && config.paths.dataDir) {
      void refreshVisualTuning()
    }
    host.innerHTML = `
      ${renderUpscalingCallout()}
      ${renderDlssRuntimeCallouts()}
      <div class="flat-rows">${upscalingTabFields.map(renderFieldByKey).join('')}</div>
      ${renderVisualTuningSection()}`
    return
  }

  if (settingsTab === 'keybinds') {
    if (!bindingsState && !bindingsLoading && !bindingsError) {
      void refreshBindings()
    }
    host.innerHTML = renderKeybindsTab()
    return
  }

  if (settingsTab === 'game') {
    host.innerHTML = `
      <div class="flat-rows">
        ${gameTabLaunchFields.map(renderFieldByKey).join('')}
      </div>
      ${renderAppearanceSection()}
      <div class="adv-section">
        <h3 class="adv-section-title">${esc(t('Paths & Driver Profile'))}</h3>
        <div class="flat-rows">
          ${gameTabPathKeys.map(renderPathSettingRow).join('')}
          <div class="setting-row">
            <div class="setting-info">
              <div class="setting-label-row">
                <span class="setting-label">NVIDIA Driver Shader Profile</span>
              </div>
              <p class="setting-desc">Applies NVIDIA driver profile tweaks via <code>bta6 nvprofile</code> (may ask for admin rights).</p>
            </div>
            <div class="setting-control-cell">
              <button type="button" class="btn sm" data-process="profile">${icons.spark}<span>Apply NV Profile</span></button>
            </div>
          </div>
        </div>
      </div>`
    updateChrome()
    return
  }

  // Advanced tab: search bar + Engine Tuning + Overrides + Untested 65 engine fields
  const words = search.toLowerCase().trim().split(/\s+/).filter(Boolean)
  const matches = (...parts: string[]): boolean => {
    if (!words.length) return true
    const hay = parts.join(' ').toLowerCase()
    return words.every(w => hay.includes(w))
  }

  const filterKeys = (keys: string[], groupLabel: string): string =>
    keys
      .map(key => {
        const def = definitions.get(key)
        if (def && matches(groupLabel, key, def.label, def.description, ...def.choices)) {
          return renderTitleSettingRow(def)
        }
        const lf = launchFields.find(f => f.key === key)
        if (lf && matches(groupLabel, key, lf.label, lf.description, ...(lf.choices?.map(c => c[1]) ?? []))) {
          return renderLaunchFieldRow(lf)
        }
        return ''
      })
      .join('')

  const engineHtml = filterKeys(advancedEngineFields, 'engine performance tuning')
  const overridesHtml =
    filterKeys(advancedOverrideFields, 'overrides entitlements mfg unlocker') +
    (matches('shader replacements folder override', 'shaderReplace') ? renderPathSettingRow('shaderReplace') : '')

  const promotedManualSet = new Set(qualityManualFields)
  const advancedDefs = [...definitions.values()].filter(def => def.advanced && !promotedManualSet.has(def.key))
  let untestedCount = 0
  const untestedGroupsHtml = advancedGroups
    .map(group => {
      const defs = advancedDefs.filter(
        def =>
          advancedGroup(def) === group &&
          matches('untested engine graphics', group, def.key, def.label, def.description, ...def.choices),
      )
      if (!defs.length) return ''
      untestedCount += defs.length
      return `<div class="adv-group-title">${esc(group)} · ${defs.length}</div>
        <div class="flat-rows inset">${defs.map(renderTitleSettingRow).join('')}</div>`
    })
    .join('')

  let sections = ''
  if (engineHtml) {
    sections += `
      <div class="adv-section">
        <h3 class="adv-section-title">Engine &amp; Performance Tuning</h3>
        <div class="flat-rows">${engineHtml}</div>
      </div>`
  }
  if (overridesHtml) {
    sections += `
      <div class="adv-section">
        <h3 class="adv-section-title">Overrides &amp; Entitlements</h3>
        <div class="flat-rows">${overridesHtml}</div>
      </div>`
  }
  if (untestedGroupsHtml) {
    const isOpen = words.length > 0 || untestedOpen
    sections += `
      <details class="card adv-disclosure" id="advanced-disclosure"${isOpen ? ' open' : ''}>
        <summary>
          <span class="card-head-left">
            <span class="card-title">Untested Title Graphics</span>
            <span class="card-subtitle">${untestedCount} raw engine settings · host effect untested</span>
          </span>
          <span class="chevron">${icons.chevron}</span>
        </summary>
        ${untestedGroupsHtml}
      </details>`
  }

  host.innerHTML = `
    <div class="adv-search-row">
      <div class="search-wrap">
        <span class="search-icon">${icons.search}</span>
        <input type="text" class="input" id="setting-search" value="${esc(search)}"
          placeholder="Filter advanced &amp; engine settings…" autocomplete="off" spellcheck="false" aria-label="Filter advanced settings">
        <button type="button" class="search-clear" id="search-clear" data-action="clear-search" aria-label="Clear search"${search ? '' : ' hidden'}>${icons.close}</button>
      </div>
      <button type="button" class="btn sm ghost" data-action="reload-settings" title="Reload settings.ini from disk">
        ${icons.refresh}<span>Reload INI</span>
      </button>
    </div>
    ${sections || `<div class="empty-state">No advanced settings match “${esc(search.trim())}”.</div>`}`
}

function renderSettings(): string {
  const visibleTabs = advancedSettingsMode
    ? settingsTabs
    : settingsTabs.filter(item => item.id !== 'advanced')
  if (!advancedSettingsMode && settingsTab === 'advanced') {
    settingsTab = 'graphics'
  }
  return `
    <div class="settings-shell">
      <div class="tabs-row">
        <div class="underline-tabs" role="tablist" aria-label="Settings categories">
          ${visibleTabs
            .map(
              item => `<button type="button" class="underline-tab" role="tab" data-settings-tab="${item.id}" aria-selected="${settingsTab === item.id}">${esc(t(item.label))}</button>`,
            )
            .join('')}
        </div>
        <div class="settings-header-right">
          <button type="button" class="btn sm primary" data-action="apply-all-settings" title="Grava todas as alterações em 1 lote dedupicado, audita travas 1440p/4K e volta pronto para Jogar">
            ${icons.check}<span>Aplicar &amp; Pronto</span>
          </button>
          <button type="button" class="btn sm ${advancedSettingsMode ? 'primary' : 'ghost'}" data-action="toggle-advanced-mode" aria-pressed="${advancedSettingsMode}" title="Alternar entre Modo Simples (recomendado) e Modo Avançado (+70 opções brutas do motor)">
            <span>${advancedSettingsMode ? 'Modo: Avançado (Ativo)' : 'Modo: Simples (+70 opções)'}</span>
          </button>
          <span class="sync-pill" id="settings-sync-pill"><span class="dot ok"></span><span>${esc(t('Auto-saved'))}</span></span>
          <button type="button" class="link-btn quiet" id="reset-tab-btn" data-action="reset-tab">
            ${icons.revert}<span>${esc(t('Reset tab'))}</span>
          </button>
        </div>
      </div>
      <div class="settings-content" id="settings-content"></div>
    </div>`
}

function syncSliderInPlace(key: string): void {
  const current = settingValue(key)
  const slider = document.querySelector<HTMLInputElement>(`input[data-slider="${CSS.escape(key)}"]`)
  if (!slider) return
  const sl = formatSliderReadout(key, current)
  slider.value = String(sl.index)
  slider.style.setProperty('--fill', `${sl.pct}%`)
  slider.classList.toggle('is-default', sl.isDefault)
  const readout = el('slider-readout-' + key)
  if (readout) {
    readout.textContent = sl.text
    readout.classList.toggle('is-default', sl.isDefault)
  }
  const row = slider.closest<HTMLElement>('.setting-row')
  if (row) row.classList.toggle('is-modified', isTitleModified(key))
}

function refreshSettingsViewPreservingFocus(): void {
  if (tab === 'Play') {
    updateQuickGraphics()
    return
  }
  if (tab !== 'Settings') return
  const activeEl = document.activeElement
  const activeKey =
    activeEl instanceof HTMLElement
      ? activeEl.id || activeEl.dataset.segKey || activeEl.dataset.option || activeEl.dataset.setting
      : undefined
  const activeSegVal = activeEl instanceof HTMLElement ? activeEl.dataset.segValue : undefined
  drawSettingsTabContent()
  if (activeKey) {
    const nextFocus = activeSegVal
      ? document.querySelector<HTMLElement>(
          `button[data-seg-key="${CSS.escape(activeKey)}"][data-seg-value="${CSS.escape(activeSegVal)}"]`,
        )
      : el(activeKey)
    nextFocus?.focus({ preventScroll: true })
  }
}

/* ============================================================================
 * RUNTIMES VIEW
 * ============================================================================ */

function runtimeFolderFor(pkg: Package): string {
  const root = larpRootDir()
  if (!root) return ''
  return pkg.folder ? `${root}\\${pkg.folder}` : root
}

function renderRuntimeBadgeHtml(status: string): string {
  if (status === 'Verified') return `${icons.shieldCheck}<span>SHA-256 Verified</span>`
  if (status === 'Downloading') return `<span class="dot live"></span><span>Downloading</span>`
  if (status === 'Installed') return `<span class="dot warn"></span><span>Hash Mismatch</span>`
  return `<span class="dot hollow"></span><span>Missing</span>`
}

function renderRuntimes(): string {
  const root = larpRootDir()
  const needed = coreRuntimes()
  const missingCount = needed.filter(p => p.status === 'Missing').length
  const neededVerified = needed.filter(p => p.status === 'Verified').length
  const canInstallAll = missingCount > 0 && !!config.paths.larpExe

  const gpuName = hardware?.gpu || 'GPU não detectada'
  const vramGb = hardware?.vramBytes ? `${(hardware.vramBytes / (1024 ** 3)).toFixed(1)} GB VRAM` : ''
  const ramGb = hardware?.ramBytes ? `${Math.round(hardware.ramBytes / (1024 ** 3))} GB RAM` : ''
  const coresTxt = hardware?.logicalCores ? `${hardware.logicalCores} threads` : ''
  const hwSpecs = [gpuName, vramGb, ramGb, coresTxt].filter(Boolean).join(' · ')
  const recUpscaler = (hardware?.recommendedUpscaler || 'fsr').toUpperCase()
  const recConsole = hardware?.recommendedConsole === 'series-x' ? 'Series X' : 'Series S'
  const recStream = hardware?.recommendedStreamMb ?? 1800

  const listHtml = packages.length
    ? packages
        .map(pkg => {
          const isDownloading = runtimeBusy && runtimeProgress?.id === pkg.id
          const status = isDownloading ? 'Downloading' : pkg.status
          const installLabel = pkg.status === 'Installed' ? 'Repair' : 'Install'
          const highlight = runtimeHighlights[pkg.id]
          const folderDisp = pkg.folder ? `${pkg.folder}\\` : '.\\'
          const dotCls =
            status === 'Verified'
              ? 'ok'
              : status === 'Downloading'
                ? 'live'
                : status === 'Installed'
                  ? 'warn'
                  : 'hollow'
          const missingNote = pkg.missing.length && pkg.tier !== 'not_needed' ? `Missing: ${pkg.missing.join(', ')}` : ''
          const mismatchNote = pkg.mismatched.length ? `SHA-256 differs: ${pkg.mismatched.join(', ')}` : ''
          const rowCls = pkg.tier === 'not_needed' ? 'runtime-row not-needed' : 'runtime-row'
          const tierCls = `runtime-tier-pill tier-${pkg.tier}`

          return `
            <article class="${rowCls}">
              <div class="runtime-info">
                <div class="runtime-title-line">
                  <span class="dot ${dotCls}" id="rt-dot-${esc(pkg.id)}"></span>
                  <h2 class="runtime-title">${esc(pkg.title)}</h2>
                  <span class="${tierCls}" title="${esc(pkg.tierReason)}">${esc(tierBadgeLabel(pkg.tier))}</span>
                  ${highlight ? `<span class="runtime-tag">${esc(highlight)}</span>` : ''}
                  <span class="runtime-folder-tag">${esc(folderDisp)}</span>
                </div>
                <p class="runtime-detail">${esc(pkg.detail)} <span class="runtime-tier-reason">— ${esc(pkg.tierReason)}</span></p>
                ${missingNote ? `<p class="runtime-files-note">${esc(missingNote)}</p>` : ''}
                ${mismatchNote ? `<p class="runtime-files-note">${esc(mismatchNote)}</p>` : ''}
              </div>
              <div class="runtime-actions">
                <span class="verify-badge" id="badge-${esc(pkg.id)}" data-status="${esc(status)}">${renderRuntimeBadgeHtml(status)}</span>
                ${
                  pkg.status !== 'Verified'
                    ? `<button type="button" class="btn sm ${pkg.tier === 'required' || pkg.tier === 'recommended' ? 'primary' : ''}" data-runtime="${esc(pkg.id)}" data-unavailable="${!config.paths.larpExe}">${icons.download}<span>${installLabel}</span></button>`
                    : ''
                }
                <button type="button" class="btn sm" data-runtime="import" data-package="${esc(pkg.id)}" data-unavailable="${!config.paths.larpExe}" title="Import local verified files">
                  ${icons.upload}<span>Import</span>
                </button>
                <button type="button" class="btn sm ghost" data-open-runtime-folder="${esc(pkg.id)}" ${!root ? 'disabled' : ''} title="Open ${esc(runtimeFolderFor(pkg) || 'runtime folder')}">
                  ${icons.folder}<span>Folder</span>
                </button>
              </div>
              <div class="runtime-progress-slot" id="progress-${esc(pkg.id)}" hidden>
                <div class="runtime-progress-meta">
                  <span id="progress-label-${esc(pkg.id)}"></span>
                  <span id="progress-pct-${esc(pkg.id)}"></span>
                </div>
                <div class="progress-track indeterminate" id="progress-track-${esc(pkg.id)}">
                  <div class="progress-fill" id="progress-fill-${esc(pkg.id)}"></div>
                </div>
              </div>
            </article>`
        })
        .join('')
    : `<div class="empty-state">${runtimeLoading ? 'Verifying local runtime SHA-256 digests…' : 'Configure bta6.exe first to inspect runtimes.'}</div>`

  return `
    <div class="runtimes-stack">
      <section class="hw-profile-banner">
        <div class="hw-profile-main">
          <strong>Hardware Detectado:</strong> ${esc(hwSpecs)}
        </div>
        <div class="hw-profile-rec">
          Perfil ideal sugerido: <strong>${esc(recConsole)}</strong> · Upscaler <strong>${esc(recUpscaler)}</strong> · Stream Budget <strong>${recStream} MB</strong> (pré-requisitos filtrados automaticamente para sua GPU)
        </div>
      </section>
      <section class="runtimes-header-bar">
        <div class="runtimes-summary">
          <div class="runtimes-summary-top">
            <span class="card-title">Runtimes &amp; Pré-requisitos</span>
            <span class="readiness-pill">
              <span class="dot ${neededVerified === needed.length && needed.length > 0 ? 'ok' : 'warn'}"></span>
              <span>${neededVerified}/${needed.length || 3} Essenciais p/ sua GPU</span>
            </span>
          </div>
          <div class="runtimes-dir">
            <span class="runtimes-dir-text" title="${esc(root || 'Not configured')}">${esc(root || 'Configure bta6.exe to set runtime directory')}</span>
            ${root ? `<button type="button" class="btn sm icon-only ghost" data-action="copy-runtime-dir" title="Copy runtime folder path" aria-label="Copy runtime folder path">${icons.copy}</button>` : ''}
          </div>
        </div>
        <div class="runtimes-top-actions">
          <button type="button" class="btn sm" data-action="refresh-runtimes"${runtimeLoading ? ' disabled' : ''}>
            ${icons.refresh}<span>Recheck</span>
          </button>
          <button type="button" class="btn sm" data-open-runtime-folder="" ${!root ? 'disabled' : ''}>
            ${icons.folder}<span>Open Folder</span>
          </button>
          <button type="button" class="btn primary" data-runtime="all" data-unavailable="${!canInstallAll}">
            ${icons.download}<span>${missingCount > 0 ? `Instalar Essenciais (${missingCount})` : 'Tudo Pronto p/ sua GPU'}</span>
          </button>
        </div>
      </section>

      <section class="card" id="runtime-list" aria-label="Runtime packages">
        ${listHtml}
      </section>
    </div>`
}

function drawRuntimeProgress(): void {
  for (const pkg of packages) {
    const slot = el('progress-' + pkg.id)
    const badge = el('badge-' + pkg.id)
    const dot = el('rt-dot-' + pkg.id)
    if (!slot || !badge) continue

    const update = runtimeProgress
    if (runtimeBusy && update?.id === pkg.id) {
      slot.hidden = false
      badge.dataset.status = 'Downloading'
      badge.innerHTML = renderRuntimeBadgeHtml('Downloading')
      if (dot) dot.className = 'dot live'

      const labelEl = el('progress-label-' + pkg.id)
      const pctEl = el('progress-pct-' + pkg.id)
      const track = el('progress-track-' + pkg.id)
      const fill = el('progress-fill-' + pkg.id)

      const sizeText = update.total
        ? `${formatBytes(update.bytes)} / ${formatBytes(update.total)}`
        : update.bytes > 0
          ? formatBytes(update.bytes)
          : ''
      if (labelEl) labelEl.textContent = sizeText ? `${update.message} · ${sizeText}` : update.message

      const hasTotal = update.total != null && update.total > 0
      const pct = hasTotal ? Math.min(100, Math.round((Math.min(update.bytes, update.total!) / update.total!) * 100)) : null
      if (pctEl) pctEl.textContent = pct != null ? `${pct}%` : '…'
      if (track && fill) {
        track.classList.toggle('indeterminate', !hasTotal)
        fill.style.width = pct != null ? `${pct}%` : '34%'
      }
    } else {
      slot.hidden = true
      badge.dataset.status = pkg.status
      badge.innerHTML = renderRuntimeBadgeHtml(pkg.status)
      if (dot) {
        dot.className = 'dot ' + (pkg.status === 'Verified' ? 'ok' : pkg.status === 'Installed' ? 'warn' : 'hollow')
      }
    }
  }
}

/* ============================================================================
 * CONSOLE VIEW
 * ============================================================================ */

function filteredLogs(): StoredLogLine[] {
  if (logFilter === 'all') return logLines
  return logLines.filter(line => line.category === logFilter)
}

function logFilterCounts(): { all: number; game: number; shaders: number } {
  let game = 0
  let shaders = 0
  for (const line of logLines) {
    if (line.category === 'shaders') shaders++
    else game++
  }
  return { all: logLines.length, game, shaders }
}

function formatPlainLog(line: StoredLogLine): string {
  return `[${line.timestamp}] [${line.source}] ${line.text}\n`
}

function createLogRowElement(line: StoredLogLine): HTMLDivElement {
  const row = document.createElement('div')
  row.className = 'log-row'
  row.dataset.source = line.source

  const time = document.createElement('span')
  time.className = 'log-time'
  time.textContent = line.timestamp

  const src = document.createElement('span')
  src.className = 'log-src'
  src.textContent = line.source === 'stdout' ? 'OUT' : line.source === 'stderr' ? 'ERR' : 'SYS'

  const msg = document.createElement('span')
  msg.className = 'log-msg'
  msg.textContent = line.text

  row.append(time, src, msg)
  return row
}

function updateConsoleFilterCounts(): void {
  const counts = logFilterCounts()
  const cAll = el('log-count-all')
  const cGame = el('log-count-game')
  const cShaders = el('log-count-shaders')
  if (cAll) cAll.textContent = String(counts.all)
  if (cGame) cGame.textContent = String(counts.game)
  if (cShaders) cShaders.textContent = String(counts.shaders)
  if (tab === 'Console') {
    const meta = el('topbar-meta')
    if (meta) meta.textContent = getTopbarSubtitle()
  }
}

function renderConsole(): string {
  const counts = logFilterCounts()
  return `
    <div class="console-shell">
      <div class="console-toolbar">
        <div class="pill-bar" role="group" aria-label="Console output filter">
          <button type="button" class="filter-pill" data-log-filter="all" aria-pressed="${logFilter === 'all'}">
            <span>All</span><span class="filter-pill-count" id="log-count-all">${counts.all}</span>
          </button>
          <button type="button" class="filter-pill" data-log-filter="game" aria-pressed="${logFilter === 'game'}">
            <span>Game</span><span class="filter-pill-count" id="log-count-game">${counts.game}</span>
          </button>
          <button type="button" class="filter-pill" data-log-filter="shaders" aria-pressed="${logFilter === 'shaders'}">
            <span>Shaders</span><span class="filter-pill-count" id="log-count-shaders">${counts.shaders}</span>
          </button>
        </div>
        <div class="console-actions">
          <button type="button" class="filter-pill" id="toggle-autoscroll" data-action="toggle-autoscroll" aria-pressed="${autoScroll}">
            <span>Auto-scroll</span>
          </button>
          <button type="button" class="btn sm" id="copy-logs-btn" data-action="copy-logs">${icons.copy}<span>Copy</span></button>
          <button type="button" class="btn sm" data-action="clear-logs">Clear</button>
          <button type="button" class="btn sm" data-action="open-logs">${icons.folder}<span>Open Logs Folder</span></button>
          <button type="button" class="btn sm" data-action="zip-logs" title="Zips launcher.log, the newest boot-*.err, crashes.log, settings.ini and your PC specs onto the Desktop, with your Windows user name hidden. Nothing is uploaded.">${icons.folder}<span>Zip Logs for a Report</span></button>
        </div>
      </div>
      <div class="console-surface">
        <div class="console-output" id="log-console" role="log" aria-label="Process output" tabindex="0"></div>
        <button type="button" class="btn sm primary jump-latest" id="jump-latest" data-action="jump-latest" hidden>Jump to latest</button>
      </div>
    </div>`
}

function appendConsoleLines(lines: StoredLogLine[], reset = false): void {
  const output = el('log-console')
  if (!output) return

  const matching = logFilter === 'all' ? lines : lines.filter(l => l.category === logFilter)

  if (reset) {
    output.replaceChildren()
    if (!matching.length) {
      output.innerHTML = `<div class="console-empty">No ${logFilter === 'all' ? '' : logFilter + ' '}output yet. Launch the game or prepare shaders to stream live logs.</div>`
      return
    }
  } else {
    if (!matching.length) return
    const empty = output.querySelector('.console-empty')
    if (empty) empty.remove()
  }

  const fragment = document.createDocumentFragment()
  for (const line of matching) fragment.append(createLogRowElement(line))
  output.append(fragment)

  while (output.childElementCount > MAX_LOG_LINES) {
    output.firstElementChild?.remove()
  }

  if (autoScroll) {
    output.scrollTop = output.scrollHeight
    const jump = el('jump-latest')
    if (jump) jump.hidden = true
  }
}

/* ============================================================================
 * PALETTE STUDIO (Slide-over Drawer)
 * ============================================================================ */

function setPaletteOpen(next: boolean): void {
  paletteOpen = next
  const drawer = el('palette-drawer')
  const backdrop = el('drawer-backdrop')
  const trigger = el('palette-trigger')
  if (drawer) {
    drawer.classList.toggle('open', next)
    drawer.setAttribute('aria-hidden', String(!next))
  }
  if (backdrop) backdrop.classList.toggle('open', next)
  if (trigger) trigger.setAttribute('aria-expanded', String(next))

  if (next) {
    drawPaletteDrawer()
    window.setTimeout(() => {
      drawer?.querySelector<HTMLElement>('button, input')?.focus()
    }, 50)
  } else {
    trigger?.focus()
  }
}

function drawPaletteDrawer(): void {
  const body = el('palette-drawer-body')
  const resetBtn = el<HTMLButtonElement>('palette-reset-btn')
  if (!body) return

  const activePreset = detectActivePreset(config.theme)
  const custom = hasCustomTokenOverrides(config.theme)
  const resolved = resolveEffectiveTokens(config.theme)

  const presetsHtml = PALETTE_PRESETS.map(preset => {
    const isPressed = preset.id === activePreset && !custom
    return `
      <button type="button" class="preset-card" data-preset="${preset.id}" aria-pressed="${isPressed}">
        <span class="preset-card-left">
          <span class="preset-chip" aria-hidden="true">
            <span style="background:${preset.tokens.bg}"></span>
            <span style="background:${preset.tokens.surface}"></span>
            <span style="background:${preset.tokens.accent}"></span>
          </span>
          <span>
            <span class="preset-name">${esc(preset.name)}</span><br>
            <span class="preset-tagline">${esc(preset.tagline)}</span>
          </span>
        </span>
        <span class="preset-check">${icons.check}</span>
      </button>`
  }).join('')

  const coreHtml = CORE_TOKEN_KEYS.map(key => {
    const meta = THEME_TOKENS.find(t => t.key === key)!
    const val = resolved[key]
    return `
      <div class="swatch-field">
        <span class="swatch-field-label">${esc(meta.label)}</span>
        <div class="swatch-input-row">
          <input type="color" class="swatch-picker" data-swatch-picker="${key}" value="${val}" aria-label="${esc(meta.label)} color picker">
          <input type="text" class="swatch-hex" data-swatch-hex="${key}" value="${val}" maxlength="7" spellcheck="false" aria-label="${esc(meta.label)} hex">
        </div>
      </div>`
  }).join('')

  const allTokensHtml = THEME_TOKENS.map(meta => {
    const val = resolved[meta.key]
    return `
      <div class="token-row">
        <span class="token-row-label" title="--${meta.key}">${esc(meta.label)}</span>
        <input type="color" class="swatch-picker" data-swatch-picker="${meta.key}" value="${val}" aria-label="${esc(meta.label)} picker">
        <input type="text" class="swatch-hex" data-swatch-hex="${meta.key}" value="${val}" maxlength="7" spellcheck="false" aria-label="${esc(meta.label)} hex">
      </div>`
  }).join('')

  body.innerHTML = `
    <div>
      <div class="drawer-section-label">Color Presets</div>
      <div class="preset-list">${presetsHtml}</div>
    </div>
    <div>
      <div class="drawer-section-label">Quick Swatches</div>
      <div class="swatch-grid">${coreHtml}</div>
    </div>
    <details class="tokens-disclosure" id="palette-tokens-disclosure"${tokensOpen ? ' open' : ''}>
      <summary>
        <span>All 14 CSS Tokens</span>
        <span class="chevron">${icons.chevron}</span>
      </summary>
      <div class="token-list">${allTokensHtml}</div>
    </details>`

  if (resetBtn) {
    resetBtn.textContent = custom ? 'Reset Overrides' : 'Reset Default'
    resetBtn.disabled = !custom && activePreset === 'ember'
  }
}

function applyTokenColorChange(tokenKey: string, hexValue: string, fromCoreAccent = false): void {
  const normalized = normalizeHex(hexValue)
  if (!isValidHex(normalized)) return

  if (detectActivePreset(config.theme) === 'ink') {
    const inkTokens = getPreset('ink').tokens
    config.theme.colors = { ...inkTokens, ...config.theme.colors }
  }

  config.theme.colors[tokenKey] = normalized

  if (fromCoreAccent && tokenKey === 'accent') {
    const autoInk = contrastInkForHex(normalized)
    config.theme.colors['accent-fg'] = autoInk
    for (const input of document.querySelectorAll<HTMLInputElement>(
      `[data-swatch-picker="accent-fg"], [data-swatch-hex="accent-fg"]`,
    )) {
      input.value = autoInk
      input.removeAttribute('aria-invalid')
    }
  }

  for (const input of document.querySelectorAll<HTMLInputElement>(
    `[data-swatch-picker="${CSS.escape(tokenKey)}"], [data-swatch-hex="${CSS.escape(tokenKey)}"]`,
  )) {
    if (document.activeElement !== input) input.value = normalized
    input.removeAttribute('aria-invalid')
  }

  applyThemeToDocument(config.theme)
  updatePaletteTrigger()

  const activePreset = detectActivePreset(config.theme)
  const custom = hasCustomTokenOverrides(config.theme)
  for (const btn of document.querySelectorAll<HTMLButtonElement>('.preset-card[data-preset]')) {
    btn.setAttribute('aria-pressed', String(btn.dataset.preset === activePreset && !custom))
  }
  const resetBtn = el<HTMLButtonElement>('palette-reset-btn')
  if (resetBtn) {
    resetBtn.textContent = custom ? 'Reset Overrides' : 'Reset Default'
    resetBtn.disabled = !custom && activePreset === 'ember'
  }

  scheduleColorSave()
}

/* ============================================================================
 * Main View Renderer
 * ============================================================================ */

async function persistQolConfig(label = 'BTA6 QoL salvo (hot-reload)'): Promise<void> {
  if (!qolConfig) return
  savingCount += 1
  updateSyncPill()
  try {
    qolConfig = await invoke<QolConfig>('save_qol_config', { config, qol: qolConfig })
    flashSaved(label)
  } catch (error) {
    setNotice(error, true)
  } finally {
    savingCount = Math.max(0, savingCount - 1)
    updateSyncPill()
  }
}

function scheduleQolSave(label = 'BTA6 QoL salvo (hot-reload)', delay = 180): void {
  window.clearTimeout(qolSaveTimer)
  qolSaveTimer = window.setTimeout(() => {
    void persistQolConfig(label)
  }, delay)
}

function renderQolConfigCard(): string {
  if (!qolConfig || !qolConfig.installed) return ''
  const q = qolConfig
  const speedPct = Math.max(0, Math.min(100, ((q.autoPilotSpeedKmh - 25) / (220 - 25)) * 100))
  const holdPct = Math.max(0, Math.min(100, ((q.holdThresholdMs - 150) / (700 - 150)) * 100))
  const sw = (field: string, title: string, desc: string, checked: boolean) => `
    <div class="setting-row">
      <div class="setting-info">
        <div class="setting-label-row"><span class="setting-label">${esc(title)}</span></div>
        <p class="setting-desc">${esc(desc)}</p>
      </div>
      <div class="setting-control-cell">
        <label class="switch">
          <input type="checkbox" data-qol-bool="${esc(field)}"${checked ? ' checked' : ''}>
          <span class="switch-track"></span>
        </label>
      </div>
    </div>`
  const keyRow = (field: string, title: string, desc: string, val: string) => `
    <div class="setting-row">
      <div class="setting-info">
        <div class="setting-label-row"><span class="setting-label">${esc(title)}</span></div>
        <p class="setting-desc">${esc(desc)}</p>
      </div>
      <div class="setting-control-cell">
        <input type="text" class="input" style="max-width:130px;text-align:center" data-qol-key="${esc(field)}" value="${esc(val)}" spellcheck="false" autocomplete="off" placeholder="none">
      </div>
    </div>`

  return `
    <div class="adv-section" style="margin-top:18px">
      <h3 class="adv-section-title">BTA6 Quality of Life Pack — Configuração Ao Vivo (Hot-Reload)</h3>
      <p class="setting-desc" style="margin:0 0 10px 0">Salvo automaticamente em <code>mods/BTA6_QoL/settings.ini</code> e recarregado ao vivo dentro do jogo (~500 ms) sem reiniciar.</p>
      <div class="flat-rows">
        ${sw('enabled', 'Ativar BTA6 QoL Pack', 'Chave geral do mod nativo (piloto automático, travas, vidros, setas, motor ligado).', q.enabled)}
        ${sw('phoneAutoPilot', 'Piloto Automático ao Pegar Celular', 'Com rota GPS marcada, assume o volante automaticamente quando você abre o celular no banco do motorista (retoma controle ao tocar W/A/S/D ou fechar).', q.phoneAutoPilot)}
        ${sw('autoPilotWanderFallback', 'Passeio Livre sem GPS (Manual)', 'Quando você aciona o Piloto Automático manual sem waypoint no mapa, dirige seguindo o trânsito pela cidade.', q.autoPilotWanderFallback)}
        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Estilo de Direção do Piloto Automático</span></div>
            <p class="setting-desc">Normal segue as regras de trânsito; Rápido ultrapassa; Cauteloso evita freadas bruscas.</p>
          </div>
          <div class="setting-control-cell">
            <div class="segmented" role="radiogroup" aria-label="Auto-Pilot Style">${qolDriveStyleOptions
              .map(
                opt =>
                  `<button type="button" class="seg-btn" data-qol-style="${esc(opt.value)}" aria-pressed="${q.autoPilotStyle === opt.value}">${esc(opt.label)}</button>`,
              )
              .join('')}</div>
          </div>
        </div>
        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Velocidade Máxima do Piloto Automático (km/h)</span></div>
            <p class="setting-desc">Velocidade-alvo em km/h nas vias abertas (25–220 km/h, padrão 90).</p>
          </div>
          <div class="setting-control-cell">
            <div class="kb-sens-control">
              <input type="range" class="range" data-qol-range="autoPilotSpeedKmh" min="25" max="220" step="5"
                value="${q.autoPilotSpeedKmh}" style="--fill:${speedPct}%">
              <input type="number" class="input num" data-qol-num="autoPilotSpeedKmh" min="25" max="220" step="5"
                value="${q.autoPilotSpeedKmh}">
            </div>
          </div>
        </div>
        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Gatilho do Piloto Automático Manual</span></div>
            <p class="setting-desc">Define se a tecla do Piloto Automático ativa com toque simples, segurando ou duplo toque.</p>
          </div>
          <div class="setting-control-cell">
            <div class="segmented" role="radiogroup" aria-label="Auto-Pilot Trigger">${qolTriggerOptions
              .map(
                opt =>
                  `<button type="button" class="seg-btn" data-qol-trigger="${esc(opt.value)}" aria-pressed="${q.autoPilotTrigger === opt.value}">${esc(opt.label)}</button>`,
              )
              .join('')}</div>
          </div>
        </div>
        ${keyRow('autoPilotKey', 'Tecla do Piloto Automático Manual', 'Liga/desliga o piloto automático manualmente (padrão B).', q.autoPilotKey)}
        ${sw('cruiseControl', 'Cruise Control (Piloto de Cruzeiro)', 'Trava a velocidade atual do veículo; cancela ao frear ou acionar novamente.', q.cruiseControl)}
        ${keyRow('cruiseKey', 'Tecla do Cruise Control', 'Trava/solta a velocidade de cruzeiro (padrão K).', q.cruiseKey)}
        ${sw('doorLockEnabled', 'Travar / Destravar Portas em 1 Toque', 'Alterna trava das portas do veículo com pisca de confirmação.', q.doorLockEnabled)}
        ${keyRow('doorLockKey', 'Tecla Travar Portas', 'Tranca e destranca portas dentro do carro (padrão G).', q.doorLockKey)}
        ${sw('windowsEnabled', 'Vidros Elétricos em 1 Toque', 'Abaixa ou fecha todos os vidros do veículo.', q.windowsEnabled)}
        ${keyRow('windowsKey', 'Tecla dos Vidros', 'Abaixa/fecha vidros do carro (padrão N).', q.windowsKey)}
        ${sw('keepEngineOnExit', 'Manter Motor Ligado ao Sair (Tap vs Hold)', 'Toque curto em F sai mantendo motor e faróis acesos; segurar F desliga o motor normalmente.', q.keepEngineOnExit)}
        ${keyRow('exitVehicleKey', 'Tecla de Saída do Veículo', 'Tecla monitorada para Tap vs Hold ao sair (padrão F).', q.exitVehicleKey)}
        ${sw('indicatorsEnabled', 'Setas e Pisca-Alerta', 'Ativa seta esquerda (,), seta direita (.) e pisca-alerta (/).', q.indicatorsEnabled)}
        ${keyRow('indicatorLeftKey', 'Seta Esquerda', 'Padrão Comma (,).', q.indicatorLeftKey)}
        ${keyRow('indicatorRightKey', 'Seta Direita', 'Padrão Period (.).', q.indicatorRightKey)}
        ${keyRow('hazardKey', 'Pisca-Alerta', 'Padrão Slash (/).', q.hazardKey)}
        ${sw('protectVehicle', 'Proteger Último Veículo (Anti-Despawn)', 'Marca o último carro dirigido como protegido para não sumir facilmente ao se afastar.', q.protectVehicle)}
        ${sw('walkToggleEnabled', 'Modo Caminhada (Toggle Opcional)', 'Trava velocidade de caminhada a pé (desligado por padrão; configure uma tecla se desejar).', q.walkToggleEnabled)}
        ${keyRow('walkKey', 'Tecla de Caminhada', 'Use "none" para desativar ou defina ex.: Alt / CapsLock.', q.walkKey)}
        <div class="setting-row">
          <div class="setting-info">
            <div class="setting-label-row"><span class="setting-label">Tempo de Segurar QoL (Hold Threshold ms)</span></div>
            <p class="setting-desc">Tempo para diferenciar Tap de Hold ao sair do carro e no gatilho Hold (150–700 ms).</p>
          </div>
          <div class="setting-control-cell">
            <div class="kb-sens-control">
              <input type="range" class="range" data-qol-range="holdThresholdMs" min="150" max="700" step="10"
                value="${q.holdThresholdMs}" style="--fill:${holdPct}%">
              <input type="number" class="input num" data-qol-num="holdThresholdMs" min="150" max="700" step="10"
                value="${q.holdThresholdMs}">
            </div>
          </div>
        </div>
        ${sw('showNotifications', 'Notificações Discretas na Tela', 'Exibe avisos leves no HUD quando ações QoL são acionadas.', q.showNotifications)}
      </div>
    </div>`
}

function renderMods(): string {
  const rows = modsList.length
    ? modsList
        .map(
          m => `
        <div class="mod-card">
          <div class="mod-card-meta">
            <div class="mod-card-title">
              <span>${esc(m.name)}</span>
              <span class="mod-badge">${esc(m.kind)}</span>
            </div>
            <div class="mod-card-desc">${esc(m.description)}</div>
          </div>
          ${
            m.builtin
              ? `<span class="badge ${m.enabled ? 'ok' : ''}">${m.enabled ? 'Active' : 'Off'}</span>`
              : `<button type="button" class="btn sm ${m.enabled ? 'primary' : ''}" data-action="mod-toggle" data-mod-id="${esc(m.id)}">${m.enabled ? 'Enabled' : 'Disabled'}</button>`
          }
        </div>`,
        )
        .join('')
    : `<div class="empty-state">${modsLoading ? 'Scanning mods folder…' : 'No custom mods found yet. Drop mods into the mods/ folder.'}</div>`

  return `
    <div class="mods-head">
      <button type="button" class="btn sm primary" data-action="mods-open-dir">${icons.folder}<span>Open Mods Folder</span></button>
      <button type="button" class="btn sm" data-action="mods-refresh">Refresh</button>
    </div>
    <div class="mods-list">${rows}</div>
    ${renderQolConfigCard()}
  `
}

async function refreshMods(): Promise<void> {
  modsLoading = true
  if (tab === 'Mods') renderPane()
  try {
    const [list, qol] = await Promise.all([
      invoke<ModEntry[]>('list_mods', { config }),
      invoke<QolConfig>('load_qol_config', { config }).catch(() => null),
    ])
    modsList = list
    qolConfig = qol
  } catch (error) {
    setNotice(error, true)
  } finally {
    modsLoading = false
    if (tab === 'Mods') renderPane()
  }
}

function renderPane(): void {
  const canvas = el('canvas')
  const pane = el('pane')
  if (!canvas || !pane) return

  canvas.classList.toggle('is-console', tab === 'Console')
  pane.setAttribute('aria-labelledby', 'tab-' + tab)

  switch (tab) {
    case 'Play':
      pane.innerHTML = renderPlay()
      break
    case 'Setup':
      pane.innerHTML = renderSetup()
      break
    case 'Saves':
      pane.innerHTML = renderSaves()
      break
    case 'Mods':
      pane.innerHTML = renderMods()
      break
    case 'Settings':
      pane.innerHTML = renderSettings()
      drawSettingsTabContent()
      break
    case 'Runtimes':
      pane.innerHTML = renderRuntimes()
      drawRuntimeProgress()
      break
    case 'Console':
      pane.innerHTML = renderConsole()
      appendConsoleLines(logLines, true)
      wireConsoleScroll()
      break
  }

  updateChrome()
}

function wireConsoleScroll(): void {
  const output = el('log-console')
  if (!output) return
  output.addEventListener('scroll', () => {
    const atBottom = output.scrollHeight - output.scrollTop - output.clientHeight < 36
    const jump = el('jump-latest')
    if (!atBottom && autoScroll) {
      autoScroll = false
      const btn = el('toggle-autoscroll')
      if (btn) btn.setAttribute('aria-pressed', 'false')
      if (jump) jump.hidden = false
    } else if (atBottom && !autoScroll) {
      if (jump) jump.hidden = true
    }
  })
}

/* ============================================================================
 * Backend Data Sync & IPC Actions
 * ============================================================================ */

async function refreshReady(): Promise<void> {
  const allKeys: (keyof Paths)[] = ['gameDir', 'larpExe', 'dataDir', 'cacheDir', 'bindings', 'shaderReplace']
  const requiredKeys: (keyof Paths)[] = ['gameDir', 'larpExe', 'dataDir', 'cacheDir']
  const snapshot = allKeys.map(k => config.paths[k])

  const results = await Promise.allSettled(
    allKeys.map((key, i) => invoke<void>('check_path', { key, path: snapshot[i] })),
  )

  if (allKeys.some((k, i) => config.paths[k] !== snapshot[i])) return

  const wasReady = ready
  allKeys.forEach((key, i) => {
    const field = pathFields.find(f => f.key === key)!
    const raw = snapshot[i]
    const res = results[i]
    if (res.status === 'fulfilled') {
      if (field.optional && !raw) {
        pathStates[key] = { state: 'optional', detail: key === 'shaderReplace' ? 'Auto' : 'Optional' }
      } else {
        pathStates[key] = { state: 'ok', detail: field.optional ? 'Active' : 'Ready' }
      }
    } else {
      const reason = String(res.reason ?? 'Invalid path')
      pathStates[key] = {
        state: raw ? 'error' : 'missing',
        detail: raw ? reason : 'Not set',
      }
    }
  })

  ready = requiredKeys.every(k => pathStates[k].state === 'ok')
  if (ready && !prefetchTriggered) {
    void triggerCachePrefetch()
  }
  if (tab === 'Play' && (wasReady !== ready || !ready)) {
    renderPane()
  } else if (tab === 'Play') {
    updateFactsBar()
    updateChrome()
  } else if (tab === 'Settings' && (settingsTab === 'game' || settingsTab === 'advanced')) {
    drawSettingsTabContent()
    updateChrome()
  } else {
    updateChrome()
  }
}

const VISUAL_TUNING_SLIDERS: Array<{
  key: VisualTuningKey
  label: string
  desc: string
  min: number
  max: number
  step: number
  def: number
}> = [
  {
    key: 'maskFalloff',
    label: 'Proteção Reativa RCAS (Cabelo / Água)',
    desc: 'Atenua a nitidez nas bordas móveis/reflexos sem borrar o horizonte (0.00 = sem proteção, padrão 2.85).',
    min: 0.0,
    max: 4.0,
    step: 0.05,
    def: 2.85,
  },
  {
    key: 'stippleDamp',
    label: 'Amortecedor de Pontilhado 1px (Sombras / Fios)',
    desc: 'Suaviza o pontilhado fino em sombras, cabelo e fios mantendo contornos nítidos (padrão 0.88).',
    min: 0.0,
    max: 1.0,
    step: 0.02,
    def: 0.88,
  },
  {
    key: 'fsrReactiveScale',
    label: 'FSR 3.1 Reatividade Temporal',
    desc: 'Controla o descarte de histórico em contornos/cabelo (maior = menos rastro/ghost; padrão 0.55).',
    min: 0.05,
    max: 1.0,
    step: 0.01,
    def: 0.55,
  },
  {
    key: 'fsrShadingScale',
    label: 'FSR 3.1 Sensibilidade de Disoclusão / Sombreamento',
    desc: 'Descarte de histórico atrás de contornos em movimento (1.00 = padrão AMD anti-ghost).',
    min: 0.2,
    max: 1.5,
    step: 0.05,
    def: 1.0,
  },
  {
    key: 'exposureEv',
    label: 'Exposição Pós-Upscale (EV)',
    desc: 'Ajuste fino de brilho global sem custo extra de GPU (padrão 0.00).',
    min: -1.0,
    max: 1.0,
    step: 0.02,
    def: 0.0,
  },
  {
    key: 'contrast',
    label: 'Contraste',
    desc: 'Multiplicador de contraste fundido no passe de nitidez (padrão 1.00).',
    min: 0.75,
    max: 1.25,
    step: 0.01,
    def: 1.0,
  },
  {
    key: 'saturation',
    label: 'Saturação de Cor',
    desc: 'Intensidade cromática da imagem final (padrão 1.00).',
    min: 0.7,
    max: 1.35,
    step: 0.01,
    def: 1.0,
  },
  {
    key: 'shadowLift',
    label: 'Elevação de Sombras (Dark Gamma)',
    desc: 'Clareia ou aprofunda tons escuros sem estourar o céu (padrão 0.00).',
    min: -0.12,
    max: 0.12,
    step: 0.01,
    def: 0.0,
  },
]

async function refreshVisualTuning(): Promise<void> {
  if (!config.paths.dataDir) return
  visualTuningLoading = true
  try {
    const loaded = await invoke<VisualTuning>('load_visual_tuning', {
      dataDir: config.paths.dataDir,
    })
    const changed = JSON.stringify(loaded) !== JSON.stringify(visualTuning)
    visualTuning = loaded
    if (changed && tab === 'Settings' && settingsTab === 'upscaling') {
      refreshSettingsViewPreservingFocus()
    }
  } catch {
    // Non-fatal: defaults remain active inside F10.
  } finally {
    visualTuningLoading = false
  }
}

async function persistVisualTuning(label = 'Visual & Sombras salvo (visual_tuning.ini)'): Promise<void> {
  if (!visualTuning || !config.paths.dataDir) return
  savingCount++
  updateSyncPill()
  try {
    visualTuning = await invoke<VisualTuning>('save_visual_tuning', {
      dataDir: config.paths.dataDir,
      tuning: visualTuning,
    })
    flashSaved(label)
  } catch (error) {
    setNotice(error, true)
  } finally {
    savingCount = Math.max(0, savingCount - 1)
    updateSyncPill()
  }
}

function scheduleVisualTuningSave(label = 'Visual & Sombras salvo (Sync F10)', delay = 160): void {
  window.clearTimeout(visualTuningSaveTimer)
  visualTuningSaveTimer = window.setTimeout(() => {
    void persistVisualTuning(label)
  }, delay)
}

async function resetVisualTuning(): Promise<void> {
  if (!config.paths.dataDir) return
  savingCount++
  updateSyncPill()
  try {
    visualTuning = await invoke<VisualTuning>('reset_visual_tuning', {
      dataDir: config.paths.dataDir,
    })
    flashSaved('Visual & Sombras restaurado para padrão BTA6')
    if (tab === 'Settings' && settingsTab === 'upscaling') {
      drawSettingsTabContent()
    }
  } catch (error) {
    setNotice(error, true)
  } finally {
    savingCount = Math.max(0, savingCount - 1)
    updateSyncPill()
  }
}

function renderVisualTuningSection(): string {
  if (!config.paths.dataDir) return ''
  const v = visualTuning
  if (!v) {
    return `
      <div class="adv-section" style="margin-top:18px">
        <h3 class="adv-section-title">Visual & Sombras (Sync F10 · visual_tuning.ini)</h3>
        <p class="setting-desc">Carregando ajustes de <code>7952987A/visual_tuning.ini</code>…</p>
      </div>`
  }
  const rows = VISUAL_TUNING_SLIDERS.map(s => {
    const cur = Number.isFinite(v[s.key]) ? v[s.key] : s.def
    const pct = Math.max(0, Math.min(100, ((cur - s.min) / (s.max - s.min)) * 100))
    return `
      <div class="setting-row">
        <div class="setting-info">
          <div class="setting-label-row"><span class="setting-label">${esc(s.label)}</span></div>
          <p class="setting-desc">${esc(s.desc)}</p>
        </div>
        <div class="setting-control-cell">
          <div class="kb-sens-control">
            <input type="range" class="range" data-visual-range="${esc(s.key)}" min="${s.min}" max="${s.max}" step="${s.step}"
              value="${cur.toFixed(2)}" style="--fill:${pct}%">
            <input type="number" class="input num" data-visual-num="${esc(s.key)}" min="${s.min}" max="${s.max}" step="${s.step}"
              value="${cur.toFixed(2)}">
          </div>
        </div>
      </div>`
  }).join('')
  return `
    <div class="adv-section" style="margin-top:18px">
      <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;margin-bottom:6px">
        <h3 class="adv-section-title" style="margin:0">Visual & Sombras — Sync Bidirecional F10 (<code>visual_tuning.ini</code>)</h3>
        <button type="button" class="link-btn quiet" data-action="reset-visual-tuning">Restaurar Padrão BTA6</button>
      </div>
      <p class="setting-desc" style="margin:0 0 10px 0">Compartilha o mesmo arquivo <code>7952987A/visual_tuning.ini</code> usado ao vivo no painel <strong>F10 → Visual & Sombras</strong> (zero duplicação, 0 ms de custo extra na GPU).</p>
      <div class="flat-rows">${rows}</div>
    </div>`
}

async function refreshSettings(report = false): Promise<void> {
  if (savingCount > 0 || Object.keys(pendingSettingWrites).length > 0 || !config.paths.dataDir) return
  void refreshVisualTuning()
  const request = ++settingsRequest
  try {
    const snapshot = await invoke<Values>('load_settings', { dataDir: config.paths.dataDir })
    if (request !== settingsRequest) return
    const changed = JSON.stringify(snapshot) !== JSON.stringify(values)
    values = snapshot
    if (changed) {
      if (tab === 'Play') updateQuickGraphics()
      else if (tab === 'Settings') refreshSettingsViewPreservingFocus()
    }
    if (report) setNotice('Reloaded settings.ini from disk.')
  } catch (error) {
    if (report && request === settingsRequest) setNotice(error, true)
  }
}

async function changePath(key: keyof Paths | 'mfgUnlocker', value: string): Promise<void> {
  const previous = key === 'mfgUnlocker' ? config.launch.mfgUnlocker : config.paths[key]
  if (value === previous) return
  const input = el<HTMLInputElement>('path-' + key)
  try {
    const resolved = await invoke<string>('check_path', { key, path: value })
    const finalPath = key === 'gameDir' && resolved ? resolved : value
    if (key === 'dataDir') await flushSettingWrites()
    if (key === 'mfgUnlocker') config.launch.mfgUnlocker = finalPath
    else config.paths[key] = finalPath
    if (input) input.value = input.title = finalPath
    if (key === 'gameDir' && finalPath !== value) {
      setNotice(`Pasta raiz do jogo detectada automaticamente em "${finalPath}".`)
    } else {
      setNotice()
    }
    await saveConfig(key === 'mfgUnlocker' ? 'Custom MFG DLL' : pathFields.find(f => f.key === key)?.label)

    if (key === 'dataDir') {
      settingsRequest++
      values = {}
      await refreshSettings()
      if (previous) {
        setNotice(`Data folder changed. Existing saves in "${previous}" were not moved — use PC Setup → Import Saves if you want to copy them here.`)
      }
    }
    if (key === 'bindings' || key === 'gameDir') {
      bindingsState = undefined
      await refreshBindings()
    }
    if (key === 'larpExe') {
      packages = []
      runtimesChecked = false
      runtimeRequest++
      void refreshRuntimes(tab === 'Runtimes')
    }
    if (tab === 'Settings') drawSettingsTabContent()
    await refreshReady()
  } catch (error) {
    if (input && (key === 'mfgUnlocker' ? config.launch.mfgUnlocker : config.paths[key]) === previous) {
      input.value = previous
    }
    setNotice(error, true)
  }
}

async function pickPath(key: keyof Paths | 'mfgUnlocker'): Promise<void> {
  const field = pathFields.find(f => f.key === key)
  const ext = key === 'mfgUnlocker' ? 'dll' : field?.ext
  const current = key === 'mfgUnlocker' ? config.launch.mfgUnlocker : config.paths[key]
  const chosen = await open({
    title: 'Select ' + (field?.label ?? 'MFG-Unlocker DLL'),
    directory: !ext,
    multiple: false,
    defaultPath: current || undefined,
    filters: ext ? [{ name: ext.toUpperCase() + ' files', extensions: [ext] }] : undefined,
  })
  if (typeof chosen === 'string') await changePath(key, chosen)
}

async function triggerCachePrefetch(): Promise<void> {
  if (prefetchTriggered || prefetchRunning || !ready) return
  prefetchTriggered = true
  prefetchRunning = true
  if (tab === 'Play') updateFactsBar()
  try {
    prefetchReport = await invoke<PrefetchReport>('warm_cache_prefetch', { config })
  } catch {
    // Non-fatal: prefetch is strictly opportunistic Standby Page Cache warming.
  } finally {
    prefetchRunning = false
    if (tab === 'Play') updateFactsBar()
  }
}

async function launchProcess(kind: ProcessKind): Promise<void> {
  if (isBusyProcess() || runtimeBusy) return
  if (kind === 'play' && !ready) return
  starting = true
  resetLiveMetrics(kind)
  updateChrome()
  setNotice()

  try {
    await flushSettingWrites()
    await Promise.all([configQueue, settingsQueue])
    if (kind === 'play' && config.launch.autoOptimizeOnPlay) {
      try {
        const outcome = await invoke<OptimizeOutcome>('auto_optimize_for_play', {
          closeImages: config.launch.closeOnPlay ?? [],
        })
        if (outcome.throttledPids > 0 || outcome.closedWindows > 0) {
          setNotice(`Auto-Otimizar: ${outcome.summary}`)
        }
      } catch {
        // Never block game launch if background optimizer cannot adjust a process.
      }
    }
    await invoke<void>('start_process', { config, kind, changes: {} })
  } catch (error) {
    telemetry.startedAt = null
    setNotice(error, true)
  } finally {
    starting = false
    updateChrome()
  }
}

async function stopProcess(): Promise<void> {
  if (stopping || !process?.active) return
  stopping = true
  updateChrome()
  try {
    await invoke<void>('stop_process')
  } catch (error) {
    stopping = false
    setNotice(error, true)
    updateChrome()
  }
}

async function refreshRuntimes(rerender = true): Promise<void> {
  const request = ++runtimeRequest
  runtimeLoading = true
  if (rerender && tab === 'Runtimes') renderPane()
  try {
    const next = await invoke<Package[]>('runtime_status', { larpExe: config.paths.larpExe })
    if (request === runtimeRequest) {
      packages = next
      runtimesChecked = true
    }
  } catch (error) {
    if (request === runtimeRequest && rerender) setNotice(error, true)
  } finally {
    if (request === runtimeRequest) {
      runtimeLoading = false
      if (tab === 'Runtimes') renderPane()
      else if (tab === 'Play') {
        updateQuickGraphics()
        updateFactsBar()
      } else if (tab === 'Settings' && settingsTab === 'upscaling') {
        drawSettingsTabContent()
        updateChrome()
      } else {
        updateChrome()
      }
    }
  }
}

async function installRuntimeIds(ids: string[]): Promise<void> {
  if (runtimeBusy || isBusyProcess() || !config.paths.larpExe || !ids.length) return
  runtimeBusy = true
  runtimeRequest++
  runtimeLoading = false
  setNotice()
  updateChrome()

  try {
    const larpExe = config.paths.larpExe
    for (const id of ids) {
      runtimeProgress = { id, message: `Installing ${id}…`, bytes: 0, total: null }
      updateChrome()
      drawRuntimeProgress()
      packages = await invoke<Package[]>('install_runtimes', { larpExe, id })
    }
    runtimesChecked = true
    setNotice('Installed and verified DLSS Frame Gen + MFG-Unlocker runtimes.')
  } catch (error) {
    setNotice(error, true)
    await refreshRuntimes(false)
  } finally {
    runtimeBusy = false
    runtimeProgress = undefined
    if (tab === 'Runtimes') renderPane()
    else if (tab === 'Play') {
      updateQuickGraphics()
      updateFactsBar()
    } else if (tab === 'Settings') {
      drawSettingsTabContent()
      updateChrome()
    } else {
      updateChrome()
    }
  }
}

async function runRuntimeAction(act: string, id?: string): Promise<void> {
  if (runtimeBusy || isBusyProcess() || !config.paths.larpExe) return
  let files: string[] = []
  if (act === 'import') {
    const selection = await open({
      title: 'Import runtime files',
      multiple: true,
      filters: [{ name: 'Runtime files', extensions: ['dll', 'zip', 'nupkg', 'txt'] }],
    })
    files = Array.isArray(selection) ? selection : selection ? [selection] : []
    if (!files.length || runtimeBusy || isBusyProcess()) return
  }

  runtimeBusy = true
  runtimeRequest++
  runtimeLoading = false
  runtimeProgress = {
    id: id ?? (act === 'all' ? '' : act),
    message: 'Preparing…',
    bytes: 0,
    total: null,
  }
  updateChrome()
  drawRuntimeProgress()
  setNotice()

  try {
    const larpExe = config.paths.larpExe
    packages =
      act === 'import'
        ? await invoke<Package[]>('import_runtime', { larpExe, id, files })
        : await invoke<Package[]>('install_runtimes', { larpExe, id: act === 'all' ? null : act })
    runtimesChecked = true
    setNotice(act === 'import' ? 'Verified and imported runtime files.' : 'Runtime installation complete.')
  } catch (error) {
    setNotice(error, true)
    await refreshRuntimes(false)
  } finally {
    runtimeBusy = false
    runtimeProgress = undefined
    if (tab === 'Runtimes') renderPane()
    else if (tab === 'Play') {
      updateQuickGraphics()
      updateFactsBar()
    } else if (tab === 'Settings') {
      drawSettingsTabContent()
      updateChrome()
    } else {
      updateChrome()
    }
  }
}

async function openRuntimeFolderDialog(pkgId: string): Promise<void> {
  const root = larpRootDir()
  if (!root) return
  const pkg = packages.find(p => p.id === pkgId)
  const targetDir = pkg && pkg.status !== 'Missing' && pkg.folder ? `${root}\\${pkg.folder}` : root
  try {
    await open({
      title: pkg ? `${pkg.title} — ${targetDir}` : `Runtime Directory — ${root}`,
      directory: true,
      multiple: false,
      defaultPath: targetDir,
    })
  } catch {
    await open({
      title: `Runtime Directory — ${root}`,
      directory: true,
      multiple: false,
      defaultPath: root,
    })
  }
}

/* ============================================================================
 * Settings Mutation & Presets
 * ============================================================================ */

function setLaunchOptionValue(key: keyof LaunchOptions, value: string | boolean | number | string[] | null): void {
  Object.assign(config.launch, { [key]: value })
  if (key === 'console') dropNativeOnSeriesS()
  if (key === 'resolution' && typeof value === 'string') {
    const dims = parseResolutionDims(value)
    if (dims && (dims[0] >= 3840 || dims[1] >= 2160)) {
      if (config.launch.console === 'series-s') {
        config.launch.console = 'series-x'
        setNotice('4K selecionado: Console ajustado automaticamente para Series X (Series S crasha em 4K nativo). Use Auto-Calibrar PC para otimizar upscaler e sombras 4K.', false)
      }
      if (values.local_shadow_quality === 'ultra') {
        saveTitleSetting('local_shadow_quality', 'high', 'Local shadow quality')
      }
      if (values.rt_local_shadows === 'high' || values.rt_local_shadows === 'ultra') {
        saveTitleSetting('rt_local_shadows', 'medium', 'Ray-traced local shadows')
      }
      if (values.volumetrics_raymarch_resolution_unclamped === 'on') {
        saveTitleSetting('volumetrics_raymarch_resolution_unclamped', 'off', 'Volumetric full resolution')
      }
    }
  }
  const field = launchFields.find(f => f.key === key)
  const label = key === 'resolution' ? 'Resolution' : field?.label ?? key
  const valStr = typeof value === 'boolean' ? (value ? 'On' : 'Off') : value == null ? 'Default' : Array.isArray(value) ? `${value.length} items` : formatChoiceLabel(String(value))
  void saveConfig(`${label}: ${valStr}`).catch(() => undefined)
  void refreshSettingsAudit()
  if (tab === 'Play') updateQuickGraphics()
  else refreshSettingsViewPreservingFocus()
}

function handleLaunchInput(target: HTMLInputElement | HTMLSelectElement, key: keyof LaunchOptions): void {
  if (!target.reportValidity()) return
  const field = launchFields.find(f => f.key === key)
  let value: string | boolean | number | null = target.value
  if (target instanceof HTMLInputElement) {
    if (target.type === 'checkbox') value = target.checked
    else if (target.type === 'number') value = target.value === '' ? null : target.valueAsNumber
  } else if (key === 'subrenderWorkers') {
    value = Number(target.value)
  } else if (key === 'bgFpsCap') {
    const n = Number(target.value)
    value = Number.isFinite(n) && n > 0 ? n : null
  }
  if (
    typeof value === 'number' &&
    (!Number.isFinite(value) || (field?.control === 'integer' && !Number.isSafeInteger(value)))
  ) {
    setNotice(`Enter a valid number for ${field?.label ?? key}.`, true)
    return
  }
  setLaunchOptionValue(key, value)
}

function applyBestPreset(enableDlssFg = false): void {
  const nvidia = isNvidiaGpu()
  const intel = isIntelGpu()
  const vram = vramGiB()
  const resTier = effectiveResolutionTier()
  const xessReady = packages.some(pkg => pkg.id === 'xess' && pkg.status !== 'Missing')
  const logicalThreads = hardware?.logicalCores ?? 12
  const smoothPacing = logicalThreads >= 12 ? 'on' : 'off'
  const recSubrenderWorkers = logicalThreads >= 16 ? 8 : logicalThreads >= 10 ? 6 : 4
  const recTexUpgrades = logicalThreads >= 16 ? '10' : logicalThreads >= 10 ? '5' : '2'

  // 4-Tier Hardware × CPU × RAM × Resolution Aware Calibration (1080p / 1440p / 4K):
  // - 4K ALWAYS enforces Series X (Series S crashes at native 4K) + safe shadow/volumetrics caps
  //   and picks Performance (1080p internal) on <15.5 GB or Balanced (1252p internal) on >=15.5 GB.
  // - 1440p keeps Whole-Block sharpness (100% draw, small_cull_threshold=0, grass_lod=0.5)
  //   with Quality upscaling (960p internal) on >=8 GB and Balanced on <=6 GB.
  // - 1080p keeps the proven 4-tier VRAM ladder + CPU-aware streaming/worker scaling.
  const tierPreset: 'low' | 'medium' | 'high' | 'ultra' =
    vram > 0 && vram < 7.0
      ? 'low'
      : resTier === '4k'
        ? vram >= 15.5
          ? 'high'
          : 'medium'
        : vram >= 15.5
          ? 'ultra'
          : vram >= 11.0
            ? 'high'
            : 'medium'
  const recConsole = resTier === '4k' || vram >= 11.0 ? 'series-x' : 'series-s'
  const recTexture =
    vram > 0 && vram < 5.5
      ? '2 levels down'
      : vram > 0 && vram < 7.0
        ? '1 level down'
        : 'default'
  const resTag = resTier === '4k' ? ' · 4K Fluido' : resTier === '1440p' ? ' · 1440p Fluido' : ''
  const cpuTag = ` · ${logicalThreads}T`
  const profileLabel =
    (tierPreset === 'ultra'
      ? 'Series X · Ultra Seguro'
      : tierPreset === 'high'
        ? 'Series X · High Seguro'
        : tierPreset === 'low'
          ? 'Series S · 6 GB Otimizado'
          : recConsole === 'series-x'
            ? 'Series X · Downtown Seguro'
            : 'Series S · 8 GB Downtown VRAM-Safe') + resTag + cpuTag

  config.launch.console = recConsole
  config.launch.subrenderWorkers = recSubrenderWorkers
  // Prevent VI-Ultrawide from silently downgrading standard 16:9 monitors (like 1366x768)
  // below 1080p, which drops internal upscaler resolution to ~592p and makes wires/hair blocky.
  const screenRatio = window.screen.width > 0 && window.screen.height > 0
    ? window.screen.width / window.screen.height
    : 16 / 9
  const isRealUltrawide = screenRatio >= 2.0
  if (!isRealUltrawide && config.launch.ultrawide) {
    config.launch.ultrawide = false
  }
  if (!isRealUltrawide && config.launch.resolution === 'default' && window.screen.height > 0 && window.screen.height < 1080) {
    // Supersample 1080p -> 768p display so wires, hair strands and horizon get ~2x real pixels.
    config.launch.resolution = '1920x1080'
  }
  if (vram >= 15.5) {
    config.launch.keptMipsMb = 1024
    config.launch.streamBudget = null
  } else if (vram >= 11.0) {
    config.launch.keptMipsMb = 384
    config.launch.streamBudget = 2400
  } else if (vram >= 7.0) {
    // 8 GB cards: keep 64 MiB resident + 1350 MiB stream budget so card_mb stays below
    // target_mb (cardmem level=0, zero -2 mip horizon blur, minimal PCIe shared spillover).
    config.launch.keptMipsMb = 64
    config.launch.streamBudget = 1350
  } else {
    // <= 6 GB cards: tight streaming budget + 32 MiB kept mips prevents WDDM PCIe lock.
    config.launch.keptMipsMb = 32
    config.launch.streamBudget = 1000
  }
  if (nvidia && enableDlssFg) {
    config.launch.useMfgUnlocker = true
  }
  dropNativeOnSeriesS()
  void saveConfig(`Auto-Calibrado (${profileLabel})`).catch(() => undefined)

  const commitUpscaler = (): void => {
    // Clear any stale manual mip bias so the upscaler's own mip bias runs cleanly
    // without double-bias shimmer or frayed wires.
    pendingSettingWrites.manual_mip_bias = 'default'
    delete values.manual_mip_bias

    // Clean visual presentation & CPU-aware streaming/pacing + disable blurry DoF & stock VRS.
    const cleanVisuals: Record<string, string> = {
      frame_pacing: smoothPacing,
      max_tex_upgrades_per_frame: recTexUpgrades,
      depth_of_field: 'off',
      vrs_enabled: 'off',
      dark_edges: 'off',
      vignette: 'off',
      aim_vignette: 'off',
    }
    // 4-core / <=8-thread CPUs: trim crowd/traffic slightly so high-speed map streaming
    // keeps plenty of CPU headroom without sacrificing VRAM or visual sharpness.
    if (logicalThreads <= 8) {
      cleanVisuals.crowd_density = '60%'
      cleanVisuals.traffic_density = '70%'
    }
    if (resTier === '4k') {
      cleanVisuals.volumetrics_raymarch_resolution_unclamped = 'off'
      cleanVisuals.volumetrics_quality = 'medium'
      cleanVisuals.volumetrics_lighting_quality = 'medium'
      cleanVisuals.rt_lod_light_shadows = 'off'
      cleanVisuals.grass_lod = '0.5'
    }
    for (const [k, v] of Object.entries(cleanVisuals)) {
      pendingSettingWrites[k] = v
      values[k] = v
    }

    pendingSettingWrites.texture_detail = recTexture
    if (recTexture === 'default') delete values.texture_detail
    else values.texture_detail = recTexture

    const prevFg = values.frame_generation
    const prevGen = values.frame_generator
    const hadFg = prevFg === '2x' || prevFg === '3x' || prevFg === '4x'
    if (hadFg && config.launch.vsync) {
      config.launch.vsync = false
      config.launch.allowTearing = false
      void saveConfig('Auto-Calibrado (DWM sem tearing para FG)').catch(() => undefined)
    }

    const lowTier = tierPreset === 'low'
    const pickMode = (defaultHigh: string): string => {
      if (resTier === '4k') return vram >= 15.5 ? 'balanced' : 'performance'
      if (resTier === '1440p') return lowTier ? 'balanced' : 'quality'
      return lowTier ? 'balanced' : defaultHigh
    }
    if (nvidia) {
      const keepGen = prevGen === 'xess' || prevGen === 'fsr' ? prevGen : 'dlss'
      const nextFg = hadFg ? (keepGen === 'dlss' ? prevFg : '2x') : (enableDlssFg ? '2x' : 'off')
      const mode = pickMode('quality')
      pendingSettingWrites.upscaler = 'dlss'
      pendingSettingWrites.upscaler_mode = mode
      pendingSettingWrites.upscaler_sharpening = '0.1'
      pendingSettingWrites.frame_generation = nextFg
      pendingSettingWrites.frame_generator = keepGen
      pendingSettingWrites.reflex = 'on'
      pendingSettingWrites.frame_rate = '60'
      values.upscaler = 'dlss'
      values.upscaler_mode = mode
      values.upscaler_sharpening = '0.1'
      values.frame_generation = nextFg
      values.frame_generator = keepGen
      values.reflex = 'on'
      values.frame_rate = '60'
      void flushSettingWrites(
        nextFg !== 'off'
          ? `RTX Auto-Calibrado (${profileLabel} · DLSS ${displayToken(mode)} + FG ${nextFg} ${keepGen.toUpperCase()} + Reflex)`
          : `RTX Auto-Calibrado (${profileLabel} · DLSS ${displayToken(mode)} · FPS Nativo · Reflex On)`,
      )
    } else if (intel) {
      const nextFg = hadFg ? prevFg : 'off'
      const mode = pickMode('quality')
      pendingSettingWrites.upscaler = 'xess'
      pendingSettingWrites.upscaler_mode = mode
      pendingSettingWrites.upscaler_sharpening = '0.1'
      pendingSettingWrites.frame_generation = nextFg
      pendingSettingWrites.frame_generator = 'xess'
      pendingSettingWrites.frame_rate = '60'
      values.upscaler = 'xess'
      values.upscaler_mode = mode
      values.upscaler_sharpening = '0.1'
      values.frame_generation = nextFg
      values.frame_generator = 'xess'
      values.frame_rate = '60'
      void flushSettingWrites(
        nextFg !== 'off'
          ? `Intel Arc Auto-Calibrado (${profileLabel} · XeSS ${displayToken(mode)} + FG ${nextFg} · 60 FPS cap)`
          : `Intel Arc Auto-Calibrado (${profileLabel} · XeSS ${displayToken(mode)} · FPS Nativo · 60 FPS cap)`,
      )
    } else {
      // AMD RDNA2/3/4: native FSR (auto-routes to fast FSR 3.1.6 on RDNA2/3 and hardware
      // FSR 4.1.2 on RDNA4) consumes the title's native reactive + transparency masks and
      // built-in RCAS (-8 MB VRAM, +5–9 native FPS over DP4a XeSS), paired with XeSS-FG 2x.
      const recUp = 'fsr'
      const keepGen = prevGen === 'xess' || xessReady ? 'xess' : 'fsr'
      const nextFg = hadFg ? '2x' : 'off'
      const mode = pickMode('quality')
      pendingSettingWrites.upscaler = recUp
      pendingSettingWrites.upscaler_mode = mode
      pendingSettingWrites.upscaler_sharpening = '0.1'
      pendingSettingWrites.frame_generation = nextFg
      pendingSettingWrites.frame_generator = keepGen
      pendingSettingWrites.frame_rate = '60'
      values.upscaler = recUp
      values.upscaler_mode = mode
      values.upscaler_sharpening = '0.1'
      values.frame_generation = nextFg
      values.frame_generator = keepGen
      values.frame_rate = '60'
      void flushSettingWrites(
        nextFg !== 'off'
          ? `AMD Auto-Calibrado (${profileLabel} · ${recUp.toUpperCase()} ${displayToken(mode)} · FG 2× ${keepGen.toUpperCase()} preservado)`
          : `AMD Auto-Calibrado (${profileLabel} · ${recUp.toUpperCase()} ${displayToken(mode)} · FPS Nativo · 60 FPS cap)`,
      )
    }
    void refreshSettingsAudit()
    refreshSettingsViewPreservingFocus()
  }

  if (config.paths.dataDir) {
    savingCount++
    updateSyncPill()
    void invoke<Values>('apply_quality_preset', {
      dataDir: config.paths.dataDir,
      preset: tierPreset,
    })
      .then(nextValues => {
        values = nextValues
        commitUpscaler()
      })
      .catch(() => {
        commitUpscaler()
      })
      .finally(() => {
        savingCount--
        updateSyncPill()
      })
  } else {
    commitUpscaler()
  }
}

async function resetActiveSettingsTab(): Promise<void> {
  if (settingsTab === 'keybinds') {
    capturingBind = null
    savingCount++
    updateSyncPill()
    try {
      const payload = await invoke<BindingsPayload>('reset_bindings', {
        bindingsPath: config.paths.bindings,
        gameDir: config.paths.gameDir,
      })
      bindingsState = payload.bindings
      bindingsPath = payload.path
      bindingsExists = payload.exists
      bindingsError = undefined
      if (!config.paths.bindings && payload.path) {
        config.paths.bindings = payload.path
        await invoke<void>('save_config', { config })
      }
      drawSettingsTabContent()
      flashSaved('Keybinds reset')
    } catch (error) {
      setNotice(error, true)
    } finally {
      savingCount = Math.max(0, savingCount - 1)
      updateSyncPill()
    }
    return
  }

  const resetKeys = (keys: string[]) => {
    let launchChanged = false
    for (const key of keys) {
      if (key === 'resolution') {
        config.launch.resolution = boot.defaultLaunch.resolution
        launchChanged = true
        continue
      }
      const def = definitions.get(key)
      if (def && !def.launchOnly) {
        delete values[key]
        pendingSettingWrites[key] = 'default'
      } else if (key in boot.defaultLaunch) {
        Object.assign(config.launch, { [key]: boot.defaultLaunch[key as keyof LaunchOptions] })
        launchChanged = true
      }
    }
    return launchChanged
  }

  let launchChanged = false
  let tabLabel = ''
  if (settingsTab === 'graphics') {
    tabLabel = 'Graphics'
    launchChanged = resetKeys([...graphicsTabFields, ...qualityManualFields, ...postfxFields, ...worldFields])
  } else if (settingsTab === 'upscaling') {
    tabLabel = 'Upscaling & Frame Gen'
    launchChanged = resetKeys(upscalingTabFields)
  } else if (settingsTab === 'advanced') {
    tabLabel = 'Advanced'
    const allAdv = [
      ...advancedEngineFields,
      ...advancedOverrideFields,
      ...[...definitions.values()].filter(d => d.advanced).map(d => d.key),
    ]
    launchChanged = resetKeys(allAdv)
  }

  drawSettingsTabContent()
  if (launchChanged) await saveConfig(`${tabLabel} reset`)
  await flushSettingWrites(`${tabLabel} reset`)
}

/* ============================================================================
 * PC Setup
 * ============================================================================ */

let setupChecks: SetupCheck[] = []
let setupLoading = false
let setupBusy: string | null = null
let setupResults: Record<string, string> = {}
let saveSources: SaveSource[] | null = null
let savesExtra: string | null = null

/** Mirrors `pcsetup::recommended_preset` (Rust): console and texture detail by VRAM. */
function recommendedPreset(): { console: string; texture: string } | null {
  const gb = (hardware?.vramBytes ?? 0) / 2 ** 30
  if (gb <= 0) return null
  if (gb < 7) return { console: 'series-s', texture: '2 levels down' }
  if (gb < 11) return { console: 'series-s', texture: 'default' }
  return { console: 'series-x', texture: 'default' }
}

async function refreshSetup(): Promise<void> {
  if (setupLoading) return
  setupLoading = true
  if (tab === 'Setup' || tab === 'Saves') renderPane()
  try {
    const [checks, saves] = await Promise.all([
      invoke<SetupCheck[]>('pc_checks', {
        config,
        console: config.launch.console,
        texture: settingValue('texture_detail'),
      }),
      config.paths.dataDir
        ? invoke<SaveSource[]>('find_saves', { dataDir: config.paths.dataDir, extra: savesExtra })
        : Promise.resolve([] as SaveSource[]),
    ])
    setupChecks = checks
    saveSources = saves
  } catch (error) {
    setNotice(error, true)
  } finally {
    setupLoading = false
    if (tab === 'Setup' || tab === 'Saves') renderPane()
    updateSetupBadge()
  }
}

function updateSetupBadge(): void {
  const badge = el('nav-badge-setup')
  if (!badge) return
  const problems = setupChecks.filter(c => c.status === 'bad' || c.status === 'warn').length
  badge.hidden = problems === 0
  badge.textContent = String(problems)
}

async function applySetupFix(id: string): Promise<boolean> {
  setupBusy = id
  if (tab === 'Setup' || tab === 'Saves') renderPane()
  try {
    if (id === 'preset') {
      const preset = recommendedPreset()
      if (preset) {
        if (config.launch.console !== preset.console) {
          config.launch.console = preset.console
          await saveConfig('Console: Series S')
        }
        dropNativeOnSeriesS()
        if (preset.texture !== 'default' && settingValue('texture_detail') !== preset.texture) {
          saveTitleSetting('texture_detail', preset.texture, 'Texture Detail')
          await flushSettingWrites('Recommended settings')
        }
      }
      setupResults[id] = 'Recommended settings applied.'
    } else if (id === 'gpu') {
      await invoke<void>('open_link', { name: 'bta6-releases' })
    } else if (id === 'driver') {
      await invoke<void>('open_link', { name: isNvidiaGpu() ? 'nvidia-driver' : 'amd-driver' })
    } else {
      setupResults[id] = await invoke<string>('pc_fix', { config, id })
    }
    return true
  } catch (error) {
    setupResults[id] = String(error)
    return false
  } finally {
    setupBusy = null
  }
}

async function applyAllSetupFixes(): Promise<void> {
  // Links and folder-open buttons are not fixes: leave them to their own buttons.
  const fixable = setupChecks.filter(
    c => c.fix && c.id !== 'gpu' && c.id !== 'driver' && c.id !== 'legacy-recomp-open',
  )
  for (const check of fixable) await applySetupFix(check.id)
  await refreshSetup()
  const reboot = fixable.some(c => c.reboot)
  setNotice(reboot ? 'Recommended fixes applied. Restart Windows so the pagefile / GPU scheduling changes take effect.' : 'Recommended fixes applied.')
}

function renderSetupRow(check: SetupCheck): string {
  const dot = check.status === 'ok' ? 'ok' : check.status === 'info' ? 'hollow' : 'warn'
  const label = check.status === 'ok' ? 'OK' : check.status === 'bad' ? 'Fix needed' : check.status === 'warn' ? 'Recommended' : 'Info'
  const busy = setupBusy === check.id
  const result = setupResults[check.id]
  const flags = [check.admin ? 'asks for admin' : '', check.reboot ? 'needs a restart' : ''].filter(Boolean).join(' · ')
  return `
    <article class="runtime-row setup-row" data-status="${esc(check.status)}">
      <div class="runtime-info">
        <div class="runtime-title-line">
          <span class="dot ${dot}"></span>
          <h2 class="runtime-title">${esc(check.title)}</h2>
          <span class="runtime-tag setup-tag-${esc(check.status)}">${label}</span>
        </div>
        <p class="runtime-detail">${esc(check.detail)}</p>
        ${result ? `<p class="runtime-files-note">${esc(result)}</p>` : ''}
      </div>
      <div class="runtime-actions">
        ${
          check.fix
            ? `<button type="button" class="btn sm ${check.status === 'bad' ? 'primary' : ''}" data-action="setup-fix" data-fix="${esc(check.id)}"${busy || setupBusy ? ' disabled' : ''} title="${esc(flags)}">
                ${busy ? icons.refresh : icons.check}<span>${esc(busy ? 'Applying…' : t(check.fix))}</span>
              </button>`
            : ''
        }
        ${flags && check.fix ? `<span class="setup-flags">${esc(flags)}</span>` : ''}
      </div>
    </article>`
}

function renderSaves(): string {
  if (!config.paths.dataDir) return ''
  const list = saveSources ?? []
  const rows = list.length
    ? list
        .map(src => {
          const when = src.newest ? new Date(src.newest * 1000).toLocaleString() : 'unknown date'
          return `
            <article class="runtime-row">
              <div class="runtime-info">
                <div class="runtime-title-line">
                  <span class="dot ok"></span>
                  <h2 class="runtime-title">${esc(src.label)}</h2>
                  <span class="runtime-tag">${src.slots} save${src.slots === 1 ? '' : 's'}</span>
                  ${src.alreadyActive ? `<span class="upd-pill ok">Em uso</span>` : ''}
                </div>
                <p class="runtime-detail">${esc(src.dataDir)} · newest ${esc(when)}</p>
                ${setupResults['saves:' + src.dataDir] ? `<p class="runtime-files-note">${esc(setupResults['saves:' + src.dataDir])}</p>` : ''}
              </div>
              <div class="runtime-actions">
                ${
                  src.alreadyActive
                    ? `<span class="verify-badge" data-status="Verified"><span>Já ativo no BTA6</span></span>`
                    : `<button type="button" class="btn sm primary" data-action="saves-import" data-source="${esc(src.dataDir)}"${setupBusy ? ' disabled' : ''}>
                  ${icons.download}<span>Import saves</span>
                </button>`
                }
              </div>
            </article>`
        })
        .join('')
    : `<div class="empty-state">${saveSources === null ? 'Looking for existing saves…' : 'No external saves found automatically. Pick another runtime data folder to import your saves safely.'}</div>`
  return `
    <section class="runtimes-header-bar">
      <div class="runtimes-summary">
        <div class="runtimes-summary-top">
          <span class="card-title">Import existing saves?</span>
        </div>
        <div class="runtimes-dir"><span class="runtimes-dir-text">Bring your story saves over. Your current BTA6 saves are backed up first, never deleted.</span></div>
      </div>
      <div class="runtimes-top-actions">
        <button type="button" class="btn sm" data-action="saves-browse">${icons.folder}<span>Pick folder</span></button>
      </div>
    </section>
    <section class="card" aria-label="External saves">${rows}</section>`
}

function renderSetup(): string {
  const problems = setupChecks.filter(c => c.status === 'bad' || c.status === 'warn')
  const fixable = setupChecks.filter(c => c.fix && c.id !== 'gpu' && c.id !== 'driver')
  const needsAdmin = fixable.some(c => c.admin)
  const list = setupChecks.length
    ? setupChecks.map(renderSetupRow).join('')
    : `<div class="empty-state">${setupLoading ? 'Checking your PC…' : 'Press Recheck to check your PC.'}</div>`
  return `
    <div class="runtimes-stack">
      <section class="runtimes-header-bar">
        <div class="runtimes-summary">
          <div class="runtimes-summary-top">
            <span class="card-title">PC Setup</span>
            <span class="readiness-pill">
              <span class="dot ${problems.length ? 'warn' : setupChecks.length ? 'ok' : 'hollow'}"></span>
              <span>${setupLoading ? 'Checking…' : problems.length ? `${problems.length} to look at` : setupChecks.length ? 'All good' : 'Not checked'}</span>
            </span>
          </div>
          <div class="runtimes-dir"><span class="runtimes-dir-text">${needsAdmin ? 'Some fixes ask for administrator approval once. ' : ''}Nothing changes until you press a button.</span></div>
        </div>
        <div class="runtimes-top-actions">
          <button type="button" class="btn sm" data-action="open-optimizer">${icons.setup}<span>Otimizar PC</span></button>
          <button type="button" class="btn sm" data-action="zip-logs">${icons.download}<span>Exportar Diagnóstico (.zip)</span></button>
          <button type="button" class="btn sm" data-action="setup-recheck"${setupLoading ? ' disabled' : ''}>${icons.refresh}<span>Recheck</span></button>
          <button type="button" class="btn primary" data-action="setup-apply-all"${!fixable.length || setupBusy || setupLoading ? ' disabled' : ''}>
            ${icons.check}<span>${fixable.length ? `Apply all recommended (${fixable.length})` : 'Nothing to fix'}</span>
          </button>
        </div>
      </section>
      <section class="card" aria-label="PC checks">${list}</section>
      ${renderSaves()}
    </div>`
}

function selectTab(next: Tab, focus = false): void {
  if (tab !== next) {
    tab = next
    if (notice && !notice.error) setNotice()
    renderPane()
    const canvas = el('canvas')
    if (canvas) canvas.scrollTop = 0
    if (tab === 'Settings' || tab === 'Play') void refreshSettings()
    if (tab === 'Runtimes' && !runtimeBusy) void refreshRuntimes()
    if (tab === 'Setup' || tab === 'Saves') void refreshSetup()
    if (tab === 'Mods') void refreshMods()
  }
  if (focus) el('tab-' + next)?.focus()
}

/* ============================================================================
 * Named Actions
 * ============================================================================ */

async function runAction(name: string, triggerBtn?: HTMLButtonElement): Promise<void> {
  switch (name) {
    case 'dismiss-notice':
      setNotice()
      break
    case 'notice-open-setup':
      selectTab('Setup')
      break
    case 'notice-open-graphics':
      settingsTab = 'graphics'
      selectTab('Settings')
      break
    case 'hero-play':
    case 'topbar-launch':
      if (process?.active) await stopProcess()
      else await launchProcess('play')
      break
    case 'stop-process':
      await stopProcess()
      break
    case 'rail-status':
      if (process?.active || process?.failed) selectTab('Console')
      else selectTab('Play')
      break
    case 'open-palette':
      setPaletteOpen(!paletteOpen)
      break
    case 'close-palette':
      setPaletteOpen(false)
      break
    case 'win-min':
      await getCurrentWindow().minimize()
      break
    case 'win-max':
      await getCurrentWindow().toggleMaximize()
      await syncWindowMaxState()
      break
    case 'win-close':
      await getCurrentWindow().close()
      break
    case 'palette-reset': {
      const activePreset = detectActivePreset(config.theme)
      const custom = hasCustomTokenOverrides(config.theme)
      config.theme = custom ? buildThemeForPreset(activePreset) : buildThemeForPreset('biza')
      applyThemeToDocument(config.theme)
      drawPaletteDrawer()
      updatePaletteTrigger()
      await saveConfig()
      break
    }
    case 'palette-copy': {
      const css = formatCssTokensSnippet(config.theme)
      await navigator.clipboard.writeText(css)
      if (triggerBtn) {
        const prev = triggerBtn.innerHTML
        triggerBtn.innerHTML = `${icons.check}<span>Copied</span>`
        window.clearTimeout(copyFeedbackTimer)
        copyFeedbackTimer = window.setTimeout(() => {
          triggerBtn.innerHTML = prev
        }, 1600)
      }
      break
    }
    case 'clear-search': {
      search = ''
      const inp = el<HTMLInputElement>('setting-search')
      if (inp) {
        inp.value = ''
        inp.focus()
      }
      drawSettingsTabContent()
      break
    }
    case 'apply-best-preset':
      applyBestPreset(false)
      break
    case 'apply-rtx-fg-preset':
      applyBestPreset(true)
      break
    case 'dismiss-f10-sync':
      f10SyncBanner = null
      updateQuickGraphics()
      break
    case 'sanitize-settings': {
      if (!config.paths.dataDir) break
      try {
        if (effectiveResolutionTier() === '4k' && config.launch.console === 'series-s') {
          config.launch.console = 'series-x'
          await saveConfig('Console ajustado para Series X (4K seguro)')
        }
        values = await invoke<Values>('sanitize_settings_ini', {
          dataDir: config.paths.dataDir,
          console: config.launch.console,
          resolution: config.launch.resolution,
        })
        await refreshSettingsAudit()
        refreshSettingsViewPreservingFocus()
        setNotice('settings.ini limpo sem duplicatas e blindado (backup salvo em settings.ini.bak).', false)
      } catch (error) {
        setNotice(error, true)
      }
      break
    }
    case 'apply-all-settings': {
      const startKeysPending = Object.keys(pendingSettingWrites).filter(
        k => definitions.get(k)?.when === 'start',
      )
      await flushSettingWrites('Alterações aplicadas')
      await saveConfig('Configurações sincronizadas')
      await refreshSettingsAudit()
      if (process?.active && process.kind === 'play') {
        if (startKeysPending.length > 0) {
          setNotice(
            `Alterações salvas sem duplicatas. Reinicie o jogo para aplicar: ${startKeysPending.join(', ')}.`,
            false,
          )
        } else {
          setNotice(
            'Alterações salvas e sincronizadas com o F10 sem duplicatas (opções "Requer reinício" entram na próxima abertura).',
            false,
          )
        }
      } else {
        selectTab('Play')
        setNotice('Todas as configurações aplicadas e sincronizadas sem duplicatas — pronto para Jogar.', false)
      }
      break
    }
    case 'clear-safe-start': {
      const res = await invoke<{ ok: boolean; value?: boolean; error?: string }>('clear_safe_start')
      if (res.ok) {
        safeStartPending = false
        updateQuickGraphics()
        setNotice('Safe Start limpo: a próxima abertura usará suas configurações salvas (incluindo Frame Generation).', false)
      } else {
        setNotice(res.error ?? 'Não foi possível limpar o Safe Start.', true)
      }
      break
    }
    case 'install-dlss-fg': {
      const stack = dlssFgStackState()
      const toInstall = stack.missingIds.length ? stack.missingIds : ['streamline', 'mfg']
      await installRuntimeIds(toInstall)
      if (isNvidiaGpu()) {
        applyBestPreset(true)
      }
      break
    }
    case 'reload-settings':
      await refreshSettings(true)
      break
    case 'reload-bindings':
      capturingBind = null
      await refreshBindings(true)
      break
    case 'reset-tab':
      await resetActiveSettingsTab()
      break
    case 'reset-visual-tuning':
      await resetVisualTuning()
      break
    case 'refresh-runtimes':
      await refreshRuntimes()
      break
    case 'copy-runtime-dir': {
      const dir = larpRootDir()
      if (!dir) break
      await navigator.clipboard.writeText(dir)
      setNotice('Copied runtime directory path.')
      break
    }
    case 'toggle-autoscroll': {
      autoScroll = !autoScroll
      if (triggerBtn) triggerBtn.setAttribute('aria-pressed', String(autoScroll))
      if (autoScroll) {
        const output = el('log-console')
        if (output) output.scrollTop = output.scrollHeight
        const jump = el('jump-latest')
        if (jump) jump.hidden = true
      }
      break
    }
    case 'jump-latest': {
      autoScroll = true
      const toggleBtn = el('toggle-autoscroll')
      if (toggleBtn) toggleBtn.setAttribute('aria-pressed', 'true')
      const output = el('log-console')
      if (output) output.scrollTop = output.scrollHeight
      const jump = el('jump-latest')
      if (jump) jump.hidden = true
      break
    }
    case 'copy-logs': {
      const visible = filteredLogs()
      if (!visible.length) break
      await navigator.clipboard.writeText(visible.map(formatPlainLog).join(''))
      if (triggerBtn) {
        const prev = triggerBtn.innerHTML
        triggerBtn.innerHTML = `${icons.check}<span>Copied</span>`
        window.setTimeout(() => {
          triggerBtn.innerHTML = prev
        }, 1400)
      }
      break
    }
    case 'clear-logs':
      logLines = []
      updateConsoleFilterCounts()
      appendConsoleLines([], true)
      setNotice()
      break
    case 'open-logs':
      await invoke<void>('open_logs')
      break
    case 'zip-logs': {
      const path = await invoke<string>('zip_logs', { config })
      setNotice(`Diagnóstico exportado (sanitizado, zero envio online): ${path}`)
      break
    }
    case 'snapshot-saves': {
      const msg = await invoke<string>('snapshot_saves', { dataDir: config.paths.dataDir })
      flashSaved('Snapshot salvo')
      setNotice(msg)
      break
    }
    case 'toggle-advanced-mode': {
      advancedSettingsMode = !advancedSettingsMode
      if (advancedSettingsMode) {
        settingsTab = 'advanced'
        untestedOpen = true
      } else if (settingsTab === 'advanced') {
        settingsTab = 'graphics'
      }
      if (tab === 'Settings') renderPane()
      break
    }
    case 'apply-quality-preset': {
      const preset = triggerBtn?.dataset.qualityPreset ?? ''
      if (!preset || !config.paths.dataDir) break
      savingCount++
      updateSyncPill()
      try {
        values = await invoke<Values>('apply_quality_preset', {
          dataDir: config.paths.dataDir,
          preset,
        })
        flashSaved(`Preset ${preset} salvo`)
        setNotice(`Perfil gráfico "${preset}" aplicado (50 alavancas reais do motor; resolução e upscaler preservados).`)
        if (tab === 'Settings') drawSettingsTabContent()
        else if (tab === 'Play') updateQuickGraphics()
      } finally {
        savingCount--
        updateSyncPill()
      }
      break
    }
    case 'open-optimizer': {
      optimizeOpen = true
      drawOptimizerModal()
      await refreshOptimizerPlan()
      break
    }
    case 'close-optimizer': {
      optimizeOpen = false
      drawOptimizerModal()
      break
    }
    case 'optimizer-refresh': {
      await refreshOptimizerPlan()
      break
    }
    case 'optimizer-apply': {
      if (!optimizePlan) break
      const actions: OptimizeAction[] = optimizePlan.candidates
        .filter(c => optimizeSelection[c.image]?.checked)
        .map(c => ({
          image: c.image,
          mode: optimizeSelection[c.image]?.mode ?? 'ecoqos',
        }))
      if (!actions.length) {
        setNotice('Selecione ao menos um aplicativo na lista para otimizar.', true)
        break
      }
      optimizeApplying = true
      drawOptimizerModal()
      try {
        const outcome = await invoke<OptimizeOutcome>('apply_pc_optimizer', { actions })
        const rememberClose = actions.filter(a => a.mode === 'close').map(a => a.image)
        if (rememberClose.length) {
          const merged = Array.from(new Set([...(config.launch.closeOnPlay ?? []), ...rememberClose]))
          config.launch.closeOnPlay = merged
          void saveConfig('Auto-close list')
        }
        setNotice(outcome.summary)
        await refreshOptimizerPlan()
      } finally {
        optimizeApplying = false
        drawOptimizerModal()
      }
      break
    }
    case 'kb-swap-conflict': {
      if (!keybindConflict || !bindingsState) break
      const { token, otherAction, previousToken } = keybindConflict
      const otherList = [...(bindingsState.keys[otherAction] ?? [])].filter(
        k => k.toLowerCase() !== token.toLowerCase(),
      )
      if (previousToken && !otherList.some(k => k.toLowerCase() === previousToken.toLowerCase())) {
        otherList.push(previousToken)
      }
      bindingsState.keys[otherAction] = otherList
      keybindConflict = null
      drawSettingsTabContent()
      void persistBindings('Keybinds swapped')
      break
    }
    case 'kb-dismiss-conflict':
      keybindConflict = null
      drawSettingsTabContent()
      break
    case 'optimizer-clear-autoclose': {
      config.launch.closeOnPlay = []
      await saveConfig('Auto-close limpo')
      drawOptimizerModal()
      if (tab === 'Play') updateQuickGraphics()
      break
    }
    case 'optimizer-restore': {
      const count = await invoke<number>('restore_pc_optimizer')
      setNotice(
        count > 0
          ? `Prioridades restauradas em ${count} processo(s).`
          : 'Nenhum processo estava em EcoQoS nesta sessão.',
      )
      await refreshOptimizerPlan()
      break
    }
    case 'open-link':
      await invoke<void>('open_link', { name: triggerBtn?.dataset.link ?? '' })
      break
    case 'setup-recheck':
      setupResults = {}
      await refreshSetup()
      break
    case 'setup-fix': {
      const id = triggerBtn?.dataset.fix ?? ''
      if (id) {
        await applySetupFix(id)
        await refreshSetup()
      }
      break
    }
    case 'setup-apply-all':
      await applyAllSetupFixes()
      break
    case 'saves-browse': {
      const chosen = await open({ title: 'Select folder containing existing saves', directory: true, multiple: false })
      if (typeof chosen === 'string') {
        savesExtra = chosen
        await refreshSetup()
        const found = saveSources ?? []
        if (!found.length) {
          setNotice('Nenhum save encontrado nessa pasta (aceita raiz, data\\, 7952987A\\ ou saves\\).', true)
        } else if (found.every(s => s.alreadyActive)) {
          setNotice('Essa pasta já é a pasta ativa de saves do BTA6 — seus saves já estão carregados.')
        }
      }
      break
    }
    case 'saves-import': {
      const source = triggerBtn?.dataset.source ?? ''
      if (source && config.paths.dataDir) {
        setupBusy = 'saves'
        renderPane()
        try {
          setupResults['saves:' + source] = await invoke<string>('import_saves', { source, dataDir: config.paths.dataDir })
        } catch (error) {
          setupResults['saves:' + source] = String(error)
        } finally {
          setupBusy = null
          renderPane()
        }
      }
      break
    }
    case 'check-update':
      await checkForUpdates(true)
      break
    case 'install-update': {
      const target = (triggerBtn?.dataset.target as UpdateTarget | undefined) ?? 'both'
      await installUpdate(target)
      break
    }
    case 'dismiss-update':
      updateDismissed = true
      updatePanelPinned = false
      drawUpdateUi()
      break
    case 'open-support': {
      const m = el('support-modal-backdrop')
      if (m) m.hidden = false
      break
    }
    case 'close-support': {
      const m = el('support-modal-backdrop')
      if (m) m.hidden = true
      break
    }
    case 'copy-pix': {
      await navigator.clipboard.writeText('58b8280d-4fef-415c-a23b-ecebdd71267a')
      setNotice('Chave Pix copiada para a área de transferência!')
      break
    }
    case 'mods-refresh':
      await refreshMods()
      break
    case 'mods-open-dir': {
      const dir = await invoke<string>('open_mods_dir', { config })
      setNotice(`Pasta de mods aberta: ${dir}`)
      break
    }
    case 'mod-toggle': {
      const id = triggerBtn?.dataset.modId ?? ''
      if (id) {
        await invoke<boolean>('toggle_mod', { config, id })
        await refreshMods()
      }
      break
    }
  }
}

/* ============================================================================
 * Auto-Updater (GitHub Releases, git.gtahub.st mirror)
 * ============================================================================ */

function drawUpdateUi(): void {
  const version = boot?.appVersion || '2.0.0'
  const railBtn = el<HTMLButtonElement>('rail-update-btn')
  if (railBtn) {
    railBtn.disabled = updateChecking || updateInstalling
    railBtn.classList.toggle('has-update', Boolean(updateInfo?.updateAvailable))
    if (updateInstalling) {
      railBtn.innerHTML = `<span class="dot live"></span><span class="rail-update-label">Atualizando…</span>`
    } else if (updateChecking) {
      railBtn.innerHTML = `<span class="rail-update-ver">v${esc(version)}</span><span class="rail-update-label">Verificando…</span>`
    } else if (updateInfo && !updateInfo.online) {
      railBtn.innerHTML = `<span class="rail-update-ver">v${esc(version)}</span><span class="rail-update-label">Modo Offline</span>`
      railBtn.title = `Modo Offline — jogando com arquivos locais. Clique para tentar reconectar ao GitHub.`
    } else if (updateInfo?.updateAvailable) {
      const what =
        updateInfo.launcherOutdated && updateInfo.engineOutdated
          ? 'Launcher + Game'
          : updateInfo.launcherOutdated
            ? 'Launcher'
            : 'Game/Engine'
      railBtn.innerHTML = `<span class="dot live"></span><span class="rail-update-label">Update: ${esc(what)}</span>`
      railBtn.title = `Atualização opcional disponível (v${updateInfo.latestVersion}) — clique para ver detalhes`
    } else {
      railBtn.innerHTML = `<span class="rail-update-ver">v${esc(version)}</span><span class="rail-update-label">Atualizações</span>`
      railBtn.title = `Biza's Launcher v${version} — correlacionar arquivos com GitHub`
    }
  }

  const banner = el('update-banner')
  if (!banner) return
  const show =
    updateInstalling ||
    (Boolean(updateInfo?.updateAvailable) && !updateDismissed) ||
    (Boolean(updateInfo) && updatePanelPinned)
  banner.hidden = !show
  if (!show) return

  if (updateInstalling) {
    const p = updateProgress
    const msg = p?.message || 'Preparando atualização…'
    const hasTotal = p?.total != null && p.total > 0
    const pct = hasTotal ? Math.min(100, Math.round((p!.bytes / p!.total!) * 100)) : null
    const detail =
      p?.stage === 'downloading' && hasTotal
        ? `${formatBytes(p.bytes)} / ${formatBytes(p.total!)} (${pct}%)`
        : p?.stage === 'downloading' && p.bytes > 0
          ? formatBytes(p.bytes)
          : ''
    banner.innerHTML = `
      <div class="update-banner-head">
        <div class="update-banner-copy">
          <strong>${esc(msg)}</strong>
          ${detail ? `<small>${esc(detail)}</small>` : ''}
        </div>
      </div>
      <div class="update-banner-track${pct == null ? ' indeterminate' : ''}">
        <div class="update-banner-fill" style="width:${pct ?? 35}%"></div>
      </div>`
    return
  }

  if (!updateInfo) return

  const busy = isBusyProcess() || runtimeBusy
  const sizeText = updateInfo.assetSize ? ` · Pacote ${formatBytes(updateInfo.assetSize)}` : ''

  if (!updateInfo.online) {
    banner.innerHTML = `
      <div class="update-banner-head">
        <div class="update-banner-copy">
          <strong>Modo Offline — Arquivos locais prontos para jogar</strong>
          <small>Launcher v${esc(updateInfo.currentVersion)} [${esc(shortHash(updateInfo.launcherLocalSha256))}] · Engine BTA6 [${esc(shortHash(updateInfo.engineLocalSha256))}] · A verificação com o GitHub é opcional e será retomada ao reconectar.</small>
        </div>
        <div class="update-banner-actions">
          <button type="button" class="btn sm" data-action="check-update">Tentar novamente</button>
          <button type="button" class="btn sm ghost" data-action="dismiss-update">Fechar</button>
        </div>
      </div>`
    return
  }

  const launcherHashVerified = Boolean(updateInfo.launcherRemoteSha256)
  const engineHashVerified = Boolean(updateInfo.engineRemoteSha256)
  const launcherStatusHtml = updateInfo.launcherOutdated
    ? `<span class="upd-pill warn">Desatualizado (v${esc(updateInfo.currentVersion)} [${esc(shortHash(updateInfo.launcherLocalSha256))}] → v${esc(updateInfo.latestVersion)}${updateInfo.launcherRemoteSha256 ? ` [${esc(shortHash(updateInfo.launcherRemoteSha256))}]` : ''})</span>`
    : launcherHashVerified
      ? `<span class="upd-pill ok">Atualizado (v${esc(updateInfo.currentVersion)} [${esc(shortHash(updateInfo.launcherLocalSha256))}])</span>`
      : `<span class="upd-pill ok">Build Local (v${esc(updateInfo.currentVersion)} [${esc(shortHash(updateInfo.launcherLocalSha256))}] · sem hash remoto)</span>`

  const engineStatusHtml = !updateInfo.engineExists
    ? `<span class="upd-pill warn">bta6.exe ausente localmente</span>`
    : updateInfo.engineOutdated
      ? `<span class="upd-pill warn">Desatualizado ([${esc(shortHash(updateInfo.engineLocalSha256))}] → v${esc(updateInfo.latestVersion)}${updateInfo.engineRemoteSha256 ? ` [${esc(shortHash(updateInfo.engineRemoteSha256))}]` : ''})</span>`
      : engineHashVerified
        ? `<span class="upd-pill ok">Atualizado ([${esc(shortHash(updateInfo.engineLocalSha256))}])</span>`
        : `<span class="upd-pill ok">Build Local ([${esc(shortHash(updateInfo.engineLocalSha256))}] · sem hash remoto)</span>`

  const headerTitle = updateInfo.noReleaseYet
    ? `Conectado ao GitHub — nenhuma release publicada ainda (build local v${esc(updateInfo.currentVersion)})`
    : updateInfo.updateAvailable
      ? `Atualização opcional disponível no GitHub (v${esc(updateInfo.latestVersion)}${esc(sizeText)})`
      : launcherHashVerified && engineHashVerified
        ? `Tudo atualizado com o GitHub (v${esc(updateInfo.latestVersion)})`
        : `Release GitHub v${esc(updateInfo.latestVersion)} verificada · Build Local (sincronização manual)`

  banner.innerHTML = `
    <div class="update-banner-head">
      <div class="update-banner-copy">
        <strong>${headerTitle}</strong>
        <div class="update-components">
          <div class="update-comp-row">
            <span class="update-comp-name">Biza's Launcher:</span>
            ${launcherStatusHtml}
            ${
              updateInfo.launcherOutdated
                ? `<button type="button" class="btn sm primary" data-action="install-update" data-target="launcher"${busy ? ' disabled' : ''}><span>Atualizar Launcher</span></button>`
                : ''
            }
          </div>
          <div class="update-comp-row">
            <span class="update-comp-name">Game / Engine (bta6.exe):</span>
            ${engineStatusHtml}
            ${
              updateInfo.engineOutdated
                ? `<button type="button" class="btn sm primary" data-action="install-update" data-target="engine"${busy ? ' disabled' : ''}><span>Atualizar Engine</span></button>`
                : ''
            }
          </div>
        </div>
      </div>
      <div class="update-banner-actions">
        ${
          updateInfo.launcherOutdated && updateInfo.engineOutdated
            ? `<button type="button" class="btn sm primary" data-action="install-update" data-target="both"${busy ? ' disabled' : ''}><span>Atualizar Ambos</span></button>`
            : ''
        }
        <button type="button" class="btn sm ghost" data-action="dismiss-update">${updateInfo.updateAvailable ? 'Jogar sem atualizar' : 'Fechar'}</button>
      </div>
    </div>`
}

async function checkForUpdates(manual: boolean): Promise<void> {
  if (updateChecking || updateInstalling) return
  if (manual && updateInfo?.updateAvailable && updateDismissed) {
    updateDismissed = false
    updatePanelPinned = true
    drawUpdateUi()
    return
  }
  updateChecking = true
  drawUpdateUi()
  try {
    const info = await invoke<UpdateInfo>('check_update', { larpExe: config.paths.larpExe || null })
    updateInfo = info
    if (info.updateAvailable) {
      updateDismissed = false
    }
    if (manual) {
      updatePanelPinned = true
    }
  } catch (error) {
    if (manual) setNotice(error, true)
  } finally {
    updateChecking = false
    drawUpdateUi()
  }
}

async function installUpdate(target: UpdateTarget = 'both'): Promise<void> {
  if (updateInstalling) return
  if (isBusyProcess()) {
    setNotice('Stop BTA6 before installing an update.', true)
    return
  }
  if (runtimeBusy) {
    setNotice('Wait for runtime installation to finish before updating.', true)
    return
  }
  updateInstalling = true
  updateDismissed = false
  updateProgress = { stage: 'checking', message: 'Iniciando verificação SHA-256…', bytes: 0, total: null }
  updateChrome()
  try {
    const updated = await invoke<UpdateInfo>('install_update', { larpExe: config.paths.larpExe, target })
    // Engine-only update returns without restarting the launcher: refresh transparent status immediately.
    updateInfo = updated
    updateInstalling = false
    updateProgress = undefined
    updatePanelPinned = true
    setNotice(`Engine BTA6 atualizada para v${updated.latestVersion} com sucesso!`)
    updateChrome()
  } catch (error) {
    updateInstalling = false
    updateProgress = undefined
    setNotice(error, true)
    updateChrome()
  }
}

/* ============================================================================
 * Event Delegation & Keyboard Navigation
 * ============================================================================ */

function wireEvents(): void {
  app.addEventListener('click', async event => {
    const target = event.target as HTMLElement

    if (target.id === 'drawer-backdrop') {
      setPaletteOpen(false)
      return
    }
    if (target.id === 'optimizer-modal-backdrop') {
      optimizeOpen = false
      drawOptimizerModal()
      return
    }

    const button = target.closest<HTMLButtonElement>('button')
    if (!button) return

    try {
      if (button.dataset.uiScale) {
        writeUiScale(button.dataset.uiScale)
        for (const b of document.querySelectorAll<HTMLButtonElement>('[data-ui-scale]')) {
          b.setAttribute('aria-pressed', String(b.dataset.uiScale === button.dataset.uiScale))
        }
        await applyUiScale()
        return
      } else if (button.dataset.kbCancel) {
        capturingBind = null
        drawSettingsTabContent()
        return
      } else if (button.dataset.kbBindEsc) {
        commitCapturedKey('Esc')
        return
      } else if (button.dataset.kbCapture) {
        const action = button.dataset.kbCapture
        const index = button.dataset.kbIndex !== undefined ? Number.parseInt(button.dataset.kbIndex, 10) : null
        capturingBind = { action, index: Number.isNaN(index as number) ? null : index }
        drawSettingsTabContent()
        return
      } else if (button.dataset.kbRemove && button.dataset.kbIndex !== undefined && bindingsState) {
        const action = button.dataset.kbRemove
        const idx = Number.parseInt(button.dataset.kbIndex, 10)
        const list = [...(bindingsState.keys[action] ?? [])]
        if (idx >= 0 && idx < list.length) {
          list.splice(idx, 1)
          bindingsState.keys[action] = list
          drawSettingsTabContent()
          void persistBindings('Keybind removed')
        }
        return
      } else if (button.dataset.kbContext) {
        keybindContext = button.dataset.kbContext as KeybindContext
        drawSettingsTabContent()
        return
      } else if (button.dataset.kbClear && bindingsState) {
        bindingsState.keys[button.dataset.kbClear] = []
        drawSettingsTabContent()
        void persistBindings('Keybind cleared')
        return
      } else if (button.dataset.kbAimMode && bindingsState) {
        bindingsState.aimMode = button.dataset.kbAimMode as HoldToggleMode
        drawSettingsTabContent()
        void persistBindings('Aim mode saved')
        return
      } else if (button.dataset.kbCrouchMode && bindingsState) {
        bindingsState.crouchMode = button.dataset.kbCrouchMode as HoldToggleMode
        drawSettingsTabContent()
        void persistBindings('Crouch mode saved')
        return
      } else if (button.dataset.kbSprint && bindingsState) {
        bindingsState.sprintMode = button.dataset.kbSprint as SprintMode
        drawSettingsTabContent()
        void persistBindings('Sprint mode saved')
        return
      } else if (button.dataset.kbPrompts && bindingsState) {
        bindingsState.prompts = button.dataset.kbPrompts as PromptStyle
        drawSettingsTabContent()
        void persistBindings('Button prompts saved')
        return
      } else if (button.dataset.kbAutocenter && bindingsState) {
        bindingsState.vehicleAutoCenter = button.dataset.kbAutocenter as AutoCenterMode
        drawSettingsTabContent()
        void persistBindings('Vehicle auto-center saved')
        return
      } else if (button.dataset.kbShiftConfirm && bindingsState) {
        bindingsState.vehicleShiftConfirm = button.dataset.kbShiftConfirm as VehicleShiftConfirmMode
        drawSettingsTabContent()
        void persistBindings('Car Shift confirm saved')
        return
      } else if (button.dataset.kbSideButtons && bindingsState) {
        bindingsState.menuSideButtons = button.dataset.kbSideButtons as MenuSideButtonsMode
        drawSettingsTabContent()
        void persistBindings('Menu side buttons saved')
        return
      } else if (button.dataset.qolStyle && qolConfig) {
        qolConfig.autoPilotStyle = button.dataset.qolStyle as QolDriveStyle
        if (tab === 'Mods') renderPane()
        void persistQolConfig()
        return
      } else if (button.dataset.qolTrigger && qolConfig) {
        qolConfig.autoPilotTrigger = button.dataset.qolTrigger as QolTriggerMode
        if (tab === 'Mods') renderPane()
        void persistQolConfig()
        return
      } else if (button.dataset.jumpSettings) {
        capturingBind = null
        settingsTab = button.dataset.jumpSettings as SettingsTab
        selectTab('Settings')
      } else if (button.dataset.tab) {
        capturingBind = null
        selectTab(button.dataset.tab as Tab)
      } else if (button.dataset.settingsTab) {
        capturingBind = null
        settingsTab = button.dataset.settingsTab as SettingsTab
        drawSettingsTabContent()
        const canvas = el('canvas')
        if (canvas) canvas.scrollTop = 0
      } else if (button.dataset.action) {
        await runAction(button.dataset.action, button)
      } else if (button.dataset.pick) {
        await pickPath(button.dataset.pick as keyof Paths | 'mfgUnlocker')
      } else if (button.dataset.clearPath) {
        await changePath(button.dataset.clearPath as keyof Paths | 'mfgUnlocker', '')
      } else if (button.dataset.process) {
        await launchProcess(button.dataset.process as ProcessKind)
      } else if (button.dataset.runtime) {
        await runRuntimeAction(button.dataset.runtime, button.dataset.package)
      } else if (button.dataset.openRuntimeFolder !== undefined) {
        await openRuntimeFolderDialog(button.dataset.openRuntimeFolder)
      } else if (button.dataset.segKind && button.dataset.segKey && button.dataset.segValue !== undefined) {
        const kind = button.dataset.segKind
        const key = button.dataset.segKey
        const val = button.dataset.segValue
        if (kind === 'setting') {
          saveTitleSetting(key, val)
          refreshSettingsViewPreservingFocus()
        } else {
          setLaunchOptionValue(key as keyof LaunchOptions, val)
        }
      } else if (button.dataset.revertKind && button.dataset.revertKey) {
        const kind = button.dataset.revertKind
        const key = button.dataset.revertKey
        if (kind === 'setting') {
          saveTitleSetting(key, 'default')
          refreshSettingsViewPreservingFocus()
        } else if (key === 'mfgUnlocker') {
          await changePath('mfgUnlocker', '')
        } else {
          const defVal = boot.defaultLaunch[key as keyof LaunchOptions]
          setLaunchOptionValue(key as keyof LaunchOptions, defVal)
        }
      } else if (button.dataset.logFilter) {
        logFilter = button.dataset.logFilter as LogFilter
        for (const b of document.querySelectorAll<HTMLButtonElement>('[data-log-filter]')) {
          b.setAttribute('aria-pressed', String(b.dataset.logFilter === logFilter))
        }
        appendConsoleLines(logLines, true)
      } else if (button.dataset.preset) {
        const nextPreset = button.dataset.preset as PresetId
        config.theme = buildThemeForPreset(nextPreset)
        applyThemeToDocument(config.theme)
        drawPaletteDrawer()
        updatePaletteTrigger()
        await saveConfig()
      }
    } catch (error) {
      setNotice(error, true)
    }
  })

  app.addEventListener('change', event => {
    const target = event.target as HTMLInputElement | HTMLSelectElement
    if (target.dataset.launcherLanguage) {
      const nextLang = setLanguage(target.value) as Language
      config.language = nextLang
      syncShellTranslations()
      renderPane()
      updateChrome()
      void saveConfig(t('Launcher Language')).catch(() => undefined)
    } else if (target.dataset.path) {
      void changePath(target.dataset.path as keyof Paths | 'mfgUnlocker', target.value.trim())
    } else if (target.dataset.setting) {
      saveTitleSetting(target.dataset.setting, target.value)
      refreshSettingsViewPreservingFocus()
    } else if (target.dataset.option) {
      handleLaunchInput(target, target.dataset.option as keyof LaunchOptions)
    } else if (target.dataset.kbBool && bindingsState) {
      const key = target.dataset.kbBool as
        | 'nativeAim'
        | 'invertY'
        | 'menuMouse'
        | 'wasdMenuNav'
        | 'showAltPrompt'
        | 'keyboardDriving'
        | 'nativeActions'
        | 'wheelWeaponSwitch'
      bindingsState[key] = (target as HTMLInputElement).checked
      void persistBindings('Saved')
    } else if (target.dataset.kbNum && bindingsState) {
      const key = target.dataset.kbNum as
        | 'aimSensitivity'
        | 'sensitivity'
        | 'aimAdsScale'
        | 'vehicleSensScale'
        | 'firstPersonSensScale'
        | 'holdThresholdMs'
      const parsed = Number.parseFloat(target.value)
      if (Number.isFinite(parsed) && parsed > 0) {
        bindingsState[key] =
          key === 'aimSensitivity'
            ? Math.min(0.05, Math.max(0.00005, parsed))
            : key === 'sensitivity'
              ? Math.min(5, Math.max(0.005, parsed))
              : key === 'holdThresholdMs'
                ? Math.round(Math.min(700, Math.max(150, parsed)))
                : Math.min(3.0, Math.max(0.2, parsed))
        drawSettingsTabContent()
        void persistBindings(key === 'holdThresholdMs' ? 'Hold threshold saved' : 'Sensitivity saved')
      } else {
        target.value = String(bindingsState[key])
      }
    } else if (target.dataset.qolBool && qolConfig) {
      const key = target.dataset.qolBool as
        | 'enabled'
        | 'showNotifications'
        | 'phoneAutoPilot'
        | 'autoPilotWanderFallback'
        | 'cruiseControl'
        | 'doorLockEnabled'
        | 'windowsEnabled'
        | 'keepEngineOnExit'
        | 'indicatorsEnabled'
        | 'walkToggleEnabled'
        | 'protectVehicle'
      qolConfig[key] = (target as HTMLInputElement).checked
      void persistQolConfig()
    } else if (target.dataset.qolKey && qolConfig) {
      const key = target.dataset.qolKey as
        | 'autoPilotKey'
        | 'cruiseKey'
        | 'doorLockKey'
        | 'windowsKey'
        | 'exitVehicleKey'
        | 'indicatorLeftKey'
        | 'indicatorRightKey'
        | 'hazardKey'
        | 'walkKey'
      const v = target.value.trim() || 'none'
      qolConfig[key] = v
      target.value = v
      void persistQolConfig()
    } else if (target.dataset.visualNum && visualTuning) {
      const key = target.dataset.visualNum as VisualTuningKey
      const spec = VISUAL_TUNING_SLIDERS.find(s => s.key === key)
      const parsed = Number.parseFloat(target.value)
      if (spec && Number.isFinite(parsed)) {
        const clamped = Math.max(spec.min, Math.min(spec.max, parsed))
        visualTuning[key] = Number(clamped.toFixed(2))
        target.value = clamped.toFixed(2)
        const rangeInput = document.querySelector<HTMLInputElement>(`input[data-visual-range="${key}"]`)
        if (rangeInput) {
          rangeInput.value = clamped.toFixed(2)
          const pct = Math.max(0, Math.min(100, ((clamped - spec.min) / (spec.max - spec.min)) * 100))
          rangeInput.style.setProperty('--fill', `${pct}%`)
        }
        void persistVisualTuning(`${spec.label}: ${clamped.toFixed(2)}`)
      } else if (spec) {
        target.value = visualTuning[key].toFixed(2)
      }
    } else if (target.dataset.qolNum && qolConfig) {
      const key = target.dataset.qolNum as 'autoPilotSpeedKmh' | 'holdThresholdMs'
      const parsed = Number.parseInt(target.value, 10)
      if (Number.isFinite(parsed)) {
        qolConfig[key] =
          key === 'autoPilotSpeedKmh'
            ? Math.min(220, Math.max(25, parsed))
            : Math.min(700, Math.max(150, parsed))
        if (tab === 'Mods') renderPane()
        void persistQolConfig()
      } else {
        target.value = String(qolConfig[key])
      }
    } else if (target.dataset.optCheck) {
      const img = target.dataset.optCheck
      const prev = optimizeSelection[img] ?? { checked: false, mode: 'ecoqos' as const }
      optimizeSelection[img] = { ...prev, checked: (target as HTMLInputElement).checked }
      drawOptimizerModal()
    } else if (target.dataset.optMode) {
      const img = target.dataset.optMode
      const prev = optimizeSelection[img] ?? { checked: true, mode: 'ecoqos' as const }
      optimizeSelection[img] = { ...prev, mode: target.value === 'close' ? 'close' : 'ecoqos' }
      drawOptimizerModal()
    } else if (target.dataset.swatchHex) {
      const token = target.dataset.swatchHex
      if (!isValidHex(target.value)) {
        const resolved = resolveEffectiveTokens(config.theme)
        target.value = resolved[token]
        target.removeAttribute('aria-invalid')
      }
    }
  })

  app.addEventListener('input', event => {
    const target = event.target as HTMLInputElement

    if (target.id === 'kb-search') {
      keybindSearch = target.value
      const caret = target.selectionStart
      drawSettingsTabContent()
      const nextInp = el<HTMLInputElement>('kb-search')
      if (nextInp) {
        nextInp.focus()
        if (caret != null) nextInp.setSelectionRange(caret, caret)
      }
    } else if (target.id === 'setting-search') {
      if (!search.trim()) untestedOpen = !!el<HTMLDetailsElement>('advanced-disclosure')?.open
      search = target.value
      const caret = target.selectionStart
      drawSettingsTabContent()
      const nextInp = el<HTMLInputElement>('setting-search')
      if (nextInp) {
        nextInp.focus()
        if (caret != null) nextInp.setSelectionRange(caret, caret)
      }
    } else if (target.dataset.slider) {
      const key = target.dataset.slider
      const idx = Number.parseInt(target.value, 10)
      if (key === 'upscaler_sharpening') {
        const steps = ['off', '0.1', '0.2', '0.3', '0.4', '0.5', '0.6', '0.7', '0.8', '0.9', '1']
        saveTitleSetting(key, steps[idx] ?? 'default', undefined, 180)
        syncSliderInPlace(key)
      } else if (key === 'gamma') {
        saveTitleSetting(key, String(idx), undefined, 180)
        syncSliderInPlace(key)
      }
    } else if (target.dataset.kbRange && bindingsState) {
      const key = target.dataset.kbRange as
        | 'aimSensitivity'
        | 'sensitivity'
        | 'aimAdsScale'
        | 'vehicleSensScale'
        | 'firstPersonSensScale'
        | 'holdThresholdMs'
      const parsed = Number.parseFloat(target.value)
      if (Number.isFinite(parsed) && parsed > 0) {
        bindingsState[key] = key === 'holdThresholdMs' ? Math.round(parsed) : parsed
        const min = Number.parseFloat(target.min)
        const max = Number.parseFloat(target.max)
        const pct = Math.max(0, Math.min(100, ((parsed - min) / (max - min)) * 100))
        target.style.setProperty('--fill', `${pct}%`)
        const numInput = document.querySelector<HTMLInputElement>(`input[data-kb-num="${key}"]`)
        if (numInput) numInput.value = String(bindingsState[key])
        scheduleBindingsSave(key === 'holdThresholdMs' ? 'Hold threshold saved' : 'Sensitivity saved')
      }
    } else if (target.dataset.visualRange && visualTuning) {
      const key = target.dataset.visualRange as VisualTuningKey
      const spec = VISUAL_TUNING_SLIDERS.find(s => s.key === key)
      const parsed = Number.parseFloat(target.value)
      if (spec && Number.isFinite(parsed)) {
        const clamped = Math.max(spec.min, Math.min(spec.max, parsed))
        visualTuning[key] = Number(clamped.toFixed(2))
        const pct = Math.max(0, Math.min(100, ((clamped - spec.min) / (spec.max - spec.min)) * 100))
        target.style.setProperty('--fill', `${pct}%`)
        const numInput = document.querySelector<HTMLInputElement>(`input[data-visual-num="${key}"]`)
        if (numInput) numInput.value = clamped.toFixed(2)
        scheduleVisualTuningSave(`${spec.label}: ${clamped.toFixed(2)}`)
      }
    } else if (target.dataset.qolRange && qolConfig) {
      const key = target.dataset.qolRange as 'autoPilotSpeedKmh' | 'holdThresholdMs'
      const parsed = Number.parseInt(target.value, 10)
      if (Number.isFinite(parsed)) {
        qolConfig[key] = parsed
        const min = Number.parseFloat(target.min)
        const max = Number.parseFloat(target.max)
        const pct = Math.max(0, Math.min(100, ((parsed - min) / (max - min)) * 100))
        target.style.setProperty('--fill', `${pct}%`)
        const numInput = document.querySelector<HTMLInputElement>(`input[data-qol-num="${key}"]`)
        if (numInput) numInput.value = String(parsed)
        scheduleQolSave()
      }
    } else if (target.dataset.swatchPicker) {
      const key = target.dataset.swatchPicker
      const isCore = CORE_TOKEN_KEYS.includes(key as (typeof CORE_TOKEN_KEYS)[number])
      applyTokenColorChange(key, target.value, isCore)
    } else if (target.dataset.kbBool && bindingsState) {
      const key = target.dataset.kbBool as
        | 'nativeAim'
        | 'invertY'
        | 'menuMouse'
        | 'wasdMenuNav'
        | 'showAltPrompt'
        | 'keyboardDriving'
        | 'nativeActions'
        | 'wheelWeaponSwitch'
      bindingsState[key] = (target as HTMLInputElement).checked
      void persistBindings('Saved')
    } else if (target.dataset.kbNum && bindingsState) {
      const key = target.dataset.kbNum as
        | 'aimSensitivity'
        | 'sensitivity'
        | 'aimAdsScale'
        | 'vehicleSensScale'
        | 'firstPersonSensScale'
        | 'holdThresholdMs'
      const parsed = Number.parseFloat(target.value)
      if (Number.isFinite(parsed) && parsed > 0) {
        bindingsState[key] =
          key === 'aimSensitivity'
            ? Math.min(0.05, Math.max(0.00005, parsed))
            : key === 'sensitivity'
              ? Math.min(5, Math.max(0.005, parsed))
              : key === 'holdThresholdMs'
                ? Math.round(Math.min(700, Math.max(150, parsed)))
                : Math.min(3.0, Math.max(0.2, parsed))
        drawSettingsTabContent()
        void persistBindings(key === 'holdThresholdMs' ? 'Hold threshold saved' : 'Sensitivity saved')
      } else {
        target.value = String(bindingsState[key])
      }
    } else if (target.dataset.optCheck) {
      const img = target.dataset.optCheck
      const prev = optimizeSelection[img] ?? { checked: false, mode: 'ecoqos' as const }
      optimizeSelection[img] = { ...prev, checked: (target as HTMLInputElement).checked }
      drawOptimizerModal()
    } else if (target.dataset.optMode) {
      const img = target.dataset.optMode
      const prev = optimizeSelection[img] ?? { checked: true, mode: 'ecoqos' as const }
      optimizeSelection[img] = { ...prev, mode: target.value === 'close' ? 'close' : 'ecoqos' }
      drawOptimizerModal()
    } else if (target.dataset.swatchHex) {
      const key = target.dataset.swatchHex
      if (isValidHex(target.value)) {
        const isCore = CORE_TOKEN_KEYS.includes(key as (typeof CORE_TOKEN_KEYS)[number])
        applyTokenColorChange(key, target.value, isCore)
      } else {
        target.setAttribute('aria-invalid', 'true')
      }
    }
  })

  app.addEventListener(
    'toggle',
    event => {
      const target = event.target as HTMLElement
      if (target.id === 'palette-tokens-disclosure') {
        tokensOpen = (target as HTMLDetailsElement).open
      } else if (target.id === 'advanced-disclosure') {
        untestedOpen = (target as HTMLDetailsElement).open
      } else if (target.id === 'kb-look-disclosure') {
        lookKeysOpen = (target as HTMLDetailsElement).open
      }
    },
    true,
  )

  document.addEventListener(
    'keydown',
    event => {
      if (capturingBind) {
        event.preventDefault()
        event.stopPropagation()
        if (event.key === 'Escape') {
          capturingBind = null
          drawSettingsTabContent()
          return
        }
        const token = domKeyToToken(event)
        if (token) commitCapturedKey(token)
        return
      }
      if (event.key === 'Escape' && optimizeOpen) {
        event.preventDefault()
        optimizeOpen = false
        drawOptimizerModal()
        return
      }
      if (event.key === 'Escape' && paletteOpen) {
        event.preventDefault()
        setPaletteOpen(false)
        return
      }

    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
      event.preventDefault()
      settingsTab = 'advanced'
      if (tab !== 'Settings') selectTab('Settings')
      else drawSettingsTabContent()
      el<HTMLInputElement>('setting-search')?.focus()
      return
    }

    if (!(event.target instanceof HTMLElement) || !event.target.closest('.rail-nav[role="tablist"]')) return
    const tabIds = TABS.map(t => t.id)
    const index = tabIds.indexOf(tab)
    switch (event.key) {
      case 'ArrowUp':
      case 'ArrowLeft':
        selectTab(tabIds[(index + tabIds.length - 1) % tabIds.length], true)
        break
      case 'ArrowDown':
      case 'ArrowRight':
        selectTab(tabIds[(index + 1) % tabIds.length], true)
        break
      case 'Home':
        selectTab(tabIds[0], true)
        break
      case 'End':
        selectTab(tabIds[tabIds.length - 1], true)
        break
      default:
        return
    }
    event.preventDefault()
  }, true)

  document.addEventListener(
    'mousedown',
    event => {
      if (!capturingBind) return
      const target = event.target as HTMLElement | null
      if (target?.closest('[data-kb-cancel], [data-kb-bind-esc]')) return
      event.preventDefault()
      event.stopPropagation()
      const token = mouseButtonToToken(event.button)
      if (token) commitCapturedKey(token)
    },
    true,
  )

  document.addEventListener(
    'contextmenu',
    event => {
      if (capturingBind) {
        event.preventDefault()
      }
    },
    true,
  )

  document.addEventListener(
    'wheel',
    event => {
      if (!capturingBind || event.deltaY === 0) return
      event.preventDefault()
      event.stopPropagation()
      commitCapturedKey(event.deltaY < 0 ? 'WheelUp' : 'WheelDown')
    },
    { capture: true, passive: false },
  )

  window.addEventListener('focus', () => {
    void refreshSettings()
  })

  window.setInterval(() => {
    if (!document.hidden && (tab === 'Settings' || tab === 'Play')) {
      void refreshSettings()
    }
  }, 2500)

  window.setInterval(() => {
    if (!process?.active || !telemetry.startedAt) return
    updateTopbarLiveChip()
    updateHeroLiveReadout()
    updateShaderDrawer()
    const statusText = el('rail-status-text')
    if (statusText && process.kind === 'play') {
      statusText.textContent = `Running · ${formatDuration(Date.now() - telemetry.startedAt)}`
    }
  }, 1000)
}

/* ============================================================================
 * Shell Bootstrap
 * ============================================================================ */

/* ============================================================================
 * UI Scale: the whole page zooms with the window (like a console launcher), so a
 * maximized window on a big screen gets bigger type and controls instead of empty
 * space. Design size 1040x700 = 100 %. A fixed scale can be picked in Appearance.
 * ============================================================================ */

const UI_SCALE_KEY = 'bta6.uiScale'
const UI_SCALE_CHOICES: [string, string][] = [
  ['auto', 'Auto'],
  ['0.9', '90%'],
  ['1', '100%'],
  ['1.15', '115%'],
  ['1.3', '130%'],
]
let appliedZoom = 0

function readUiScale(): string {
  try {
    const value = localStorage.getItem(UI_SCALE_KEY)
    return value && UI_SCALE_CHOICES.some(([v]) => v === value) ? value : 'auto'
  } catch {
    return 'auto'
  }
}

function writeUiScale(value: string): void {
  try {
    localStorage.setItem(UI_SCALE_KEY, value)
  } catch {
    // storage unavailable: the choice lasts for this session only
  }
}

async function autoUiZoom(): Promise<number> {
  try {
    const win = getCurrentWindow()
    const [size, factor] = await Promise.all([win.innerSize(), win.scaleFactor()])
    const fit = Math.min(size.width / factor / 1040, size.height / factor / 700)
    return Math.min(1.5, Math.max(0.85, Math.round(fit * 20) / 20))
  } catch {
    return 1
  }
}

async function applyUiScale(): Promise<void> {
  const pref = readUiScale()
  const zoom = pref === 'auto' ? await autoUiZoom() : Number(pref)
  if (!Number.isFinite(zoom) || Math.abs(zoom - appliedZoom) < 0.001) return
  appliedZoom = zoom
  try {
    await getCurrentWebview().setZoom(zoom)
  } catch {
    // outside Tauri (vite dev in a browser): CSS zoom is close enough
    document.documentElement.style.zoom = String(zoom)
  }
}

function renderUiScaleControl(): string {
  const current = readUiScale()
  return `<div class="segmented" role="radiogroup" aria-label="Interface size">${UI_SCALE_CHOICES.map(
    ([value, label]) =>
      `<button type="button" class="seg-btn" data-ui-scale="${value}" aria-pressed="${value === current}">${label}</button>`,
  ).join('')}</div>`
}

async function syncWindowMaxState(): Promise<void> {
  try {
    const maximized = await getCurrentWindow().isMaximized()
    const frame = el('app-frame')
    if (frame) frame.classList.toggle('is-maximized', maximized)
    const btn = el<HTMLButtonElement>('win-max-btn')
    if (btn) {
      btn.innerHTML = maximized ? icons.winRestore : icons.winMax
      btn.setAttribute('aria-label', maximized ? 'Restore window' : 'Maximize window')
      btn.title = maximized ? 'Restore' : 'Maximize'
    }
  } catch {
    // Ignore when running outside Tauri window context
  }
}

function syncShellTranslations(): void {
  for (const item of TABS) {
    const labelEl = document.querySelector<HTMLElement>(`#tab-${item.id} .nav-label`)
    if (labelEl) labelEl.textContent = t(item.label)
  }
  const commTitle = document.querySelector<HTMLElement>('.rail-cta-community .rail-cta-title')
  if (commTitle) commTitle.textContent = t('Join Community')
  const commSub = document.querySelector<HTMLElement>('.rail-cta-community .rail-cta-sub')
  if (commSub) commSub.textContent = t('GitHub BTA6 Oficial')
  const suppTitle = document.querySelector<HTMLElement>('.rail-cta-support .rail-cta-title')
  if (suppTitle) suppTitle.textContent = t('Support Project')
  const suppSub = document.querySelector<HTMLElement>('.rail-cta-support .rail-cta-sub')
  if (suppSub) suppSub.textContent = t('LivePix / Pix Voluntário')
  const updateLabel = document.querySelector<HTMLElement>('#rail-update-btn .rail-update-label')
  if (updateLabel && !updateInfo?.updateAvailable && !updateInstalling) {
    updateLabel.textContent = t('Check updates')
  }
  const shadersSpan = document.querySelector<HTMLElement>('.actionbar [data-process="shaders"] span')
  if (shadersSpan) shadersSpan.textContent = t('Prepare Shaders')
  const drawerTitle = document.querySelector<HTMLElement>('.drawer-head-title span')
  if (drawerTitle) drawerTitle.textContent = t('Palette Studio')
}

function mountShell(): void {
  app.innerHTML = `
    <div class="app-frame" id="app-frame">
      <div class="titlebar" data-tauri-drag-region>
        <div class="win-controls" aria-label="Window controls">
          <button type="button" class="win-btn" data-action="win-min" title="Minimize" aria-label="Minimize window">${icons.winMin}</button>
          <button type="button" class="win-btn" id="win-max-btn" data-action="win-max" title="Maximize" aria-label="Maximize window">${icons.winMax}</button>
          <button type="button" class="win-btn close" data-action="win-close" title="Close" aria-label="Close window">${icons.winClose}</button>
        </div>
      </div>

      <div class="shell">
        <aside class="rail" aria-label="Launcher navigation">
          <div class="biza-brand" data-tauri-drag-region aria-label="Biza's Launcher — Bizarelli Tunga Automóveis">
            <img class="biza-brand-logo" src="/biza-logo.png" alt="BTA6" data-tauri-drag-region />
            <div class="biza-brand-text" data-tauri-drag-region>
              <span class="biza-brand-title" data-tauri-drag-region>Biza's Launcher</span>
              <span class="biza-brand-sub" data-tauri-drag-region>BIZARELLI TUNGA AUTOMÓVEIS</span>
            </div>
          </div>
          <nav class="rail-nav" role="tablist" aria-orientation="vertical" aria-label="Primary views">
            ${TABS.map(
              item => `
              <button type="button" class="nav-item" id="tab-${item.id}" role="tab"
                data-tab="${item.id}" aria-controls="pane" aria-selected="${item.id === tab}">
                ${item.icon}
                <span class="nav-label">${item.label}</span>
                <span class="nav-meta">
                  ${item.id === 'Runtimes' ? '<span class="nav-pill" id="nav-badge-runtimes" hidden>0</span>' : ''}
                  ${item.id === 'Setup' ? '<span class="nav-pill" id="nav-badge-setup" hidden>0</span>' : ''}
                  ${item.id === 'Console' ? '<span class="dot live" id="nav-dot-console" hidden></span>' : ''}
                </span>
              </button>`,
            ).join('')}
          </nav>
          <div class="rail-cta-stack">
            <button type="button" class="rail-cta rail-cta-community" data-action="open-link" data-link="bta6-community">
              ${icons.chat}
              <div class="rail-cta-text">
                <span class="rail-cta-title">Join Community</span>
                <span class="rail-cta-sub">GitHub BTA6 Oficial</span>
              </div>
            </button>
            <button type="button" class="rail-cta rail-cta-support" data-action="open-support">
              ${icons.kofi}
              <div class="rail-cta-text">
                <span class="rail-cta-title">Support Project</span>
                <span class="rail-cta-sub">LivePix / Pix Voluntário</span>
              </div>
            </button>
          </div>
          <div class="rail-footer">
            <button type="button" class="rail-update-btn" id="rail-update-btn" data-action="check-update" title="Check for BTA6 updates on GitHub">
              <span class="rail-update-ver">v2.0.0</span>
              <span class="rail-update-label">Updates</span>
            </button>
          </div>
        </aside>

        <div class="workspace">
          <main class="canvas" id="canvas">
            <div class="canvas-inner">
              <header class="page-head">
                <h1 class="page-title" id="topbar-title">Play</h1>
                <p class="page-meta" id="topbar-meta"></p>
              </header>
              <div class="update-banner" id="update-banner" role="region" aria-label="BTA6 update" hidden></div>
              <div class="notice" id="notice" role="status" hidden></div>
              <div id="pane" role="tabpanel"></div>
            </div>
          </main>
        </div>
      </div>

      <footer class="actionbar">
        <button type="button" class="foot-status" data-action="rail-status" title="Show details">
          <span class="dot" id="rail-status-dot"></span>
          <span class="rail-status-text" id="rail-status-text" aria-live="polite">Initializing…</span>
          <span class="live-chip" id="topbar-live-chip" hidden>
            <span class="dot live"></span>
            <span class="live-chip-label" id="topbar-live-label"></span>
          </span>
        </button>
        <button type="button" class="btn text" data-process="shaders" title="Translate and cache the game's shaders ahead of play">
          ${icons.shaders}<span>Prepare Shaders</span>
        </button>
        <button type="button" class="btn primary btn-launch" id="topbar-launch" data-action="topbar-launch">
          ${icons.play}<span>Play</span>
        </button>
      </footer>
    </div>

    <div class="drawer-backdrop" id="drawer-backdrop"></div>
    <aside class="palette-drawer" id="palette-drawer" role="dialog" aria-label="Palette Studio" aria-hidden="true">
      <div class="drawer-head">
        <span class="drawer-head-title">${icons.palette}<span>Palette Studio</span></span>
        <button type="button" class="btn sm icon-only ghost" data-action="close-palette" aria-label="Close Palette Studio">${icons.close}</button>
      </div>
      <div class="drawer-body" id="palette-drawer-body"></div>
      <div class="drawer-foot">
        <button type="button" class="btn sm" id="palette-reset-btn" data-action="palette-reset">Reset</button>
        <button type="button" class="btn sm primary" data-action="palette-copy">${icons.copy}<span>Copy CSS Tokens</span></button>
      </div>
    </aside>

    <div class="support-modal-backdrop" id="support-modal-backdrop" hidden>
      <div class="support-modal" role="dialog" aria-label="Apoie o Projeto BTA6">
        <h2 style="margin:0;font-size:18px;color:#facc15;">Apoie o Projeto BTA6</h2>
        <p style="margin:0;font-size:12.5px;color:var(--fg-muted);">Projeto 100% gratuito e open-source. Se o BTA6 melhorou sua experiência, qualquer apoio voluntário ajuda nas próximas otimizações.</p>
        <img class="support-qr" src="/pix-qr.png" alt="QR Code Pix BTA6" />
        <div class="support-pix-key">58b8280d-4fef-415c-a23b-ecebdd71267a</div>
        <div style="display:flex;gap:8px;justify-content:center;flex-wrap:wrap;">
          <button type="button" class="btn sm primary" data-action="copy-pix">Copiar Chave Pix</button>
          <button type="button" class="btn sm" data-action="open-link" data-link="bta6-livepix">Abrir LivePix</button>
          <button type="button" class="btn sm ghost" data-action="close-support">Fechar</button>
        </div>
      </div>
    </div>

    <div class="support-modal-backdrop" id="optimizer-modal-backdrop" hidden>
      <div class="opt-modal" role="dialog" aria-label="Otimizar PC (Transparente e Reversível)">
        <div class="opt-modal-head">
          <div>
            <h2 class="opt-modal-title">Otimizar PC para o BTA6</h2>
            <p class="opt-modal-sub">100% transparente e reversível. Processos críticos do Windows (DWM, Explorer, Defender) são invioláveis. EcoQoS reduz prioridade sem fechar seus apps; prioridades são restauradas automaticamente ao sair do jogo.</p>
          </div>
          <button type="button" class="btn sm icon-only ghost" data-action="close-optimizer" aria-label="Fechar">${icons.close}</button>
        </div>
        <div id="optimizer-modal-body"></div>
      </div>
    </div>`
}

async function refreshOptimizerPlan(): Promise<void> {
  optimizeLoading = true
  drawOptimizerModal()
  try {
    const plan = await invoke<OptimizePlan>('scan_pc_optimizer')
    optimizePlan = plan
    const nextSel: Record<string, { checked: boolean; mode: 'ecoqos' | 'close' }> = {}
    for (const c of plan.candidates) {
      nextSel[c.image] = optimizeSelection[c.image] ?? {
        checked: c.defaultSelected,
        mode: c.defaultMode,
      }
    }
    optimizeSelection = nextSel
  } catch (error) {
    setNotice(error, true)
  } finally {
    optimizeLoading = false
    drawOptimizerModal()
  }
}

function drawOptimizerModal(): void {
  const backdrop = el('optimizer-modal-backdrop')
  const body = el('optimizer-modal-body')
  if (!backdrop || !body) return
  backdrop.hidden = !optimizeOpen
  if (!optimizeOpen) return

  if (optimizeLoading && !optimizePlan) {
    body.innerHTML = `<div class="empty-state">Analisando RAM livre, orçamento DXGI de VRAM e aplicativos em segundo plano…</div>`
    return
  }
  const plan = optimizePlan
  if (!plan) return

  const vramPct =
    plan.vramDedicatedMb > 0 ? Math.round((plan.vramBudgetMb / plan.vramDedicatedMb) * 100) : 100
  const selectedCount = plan.candidates.filter(c => optimizeSelection[c.image]?.checked).length

  const rowsHtml = plan.candidates.length
    ? plan.candidates
        .map(c => {
          const sel = optimizeSelection[c.image] ?? { checked: c.defaultSelected, mode: c.defaultMode }
          return `
            <div class="opt-row">
              <label class="opt-row-check">
                <input type="checkbox" data-opt-check="${esc(c.image)}"${sel.checked ? ' checked' : ''}>
                <span class="opt-row-info">
                  <strong>${esc(c.name)}</strong>
                  <span class="opt-row-meta">${c.processCount} proc · ${c.memoryMb} MB RAM · ${esc(c.category)}</span>
                  <small>${esc(c.reason)}</small>
                </span>
              </label>
              <select class="select-native opt-mode-select" data-opt-mode="${esc(c.image)}" aria-label="Modo para ${esc(c.name)}">
                <option value="ecoqos"${sel.mode === 'ecoqos' ? ' selected' : ''}>EcoQoS (suave)</option>
                <option value="close"${sel.mode === 'close' ? ' selected' : ''}>Fechar (WM_CLOSE)</option>
              </select>
            </div>`
        })
        .join('')
    : `<div class="empty-state">Nenhum aplicativo concorrente de VRAM/DWM detectado em segundo plano. Seu PC já está limpo!</div>`

  body.innerHTML = `
    <div class="opt-metrics">
      <div class="opt-metric">
        <span>RAM Livre</span>
        <strong class="${plan.standbyRecommended ? 'warn' : ''}">${(plan.freeRamMb / 1024).toFixed(1)} / ${(plan.totalRamMb / 1024).toFixed(0)} GiB</strong>
      </div>
      <div class="opt-metric">
        <span>Orçamento VRAM (DXGI)</span>
        <strong class="${plan.vramPressure ? 'warn' : ''}">${(plan.vramBudgetMb / 1024).toFixed(1)} / ${(plan.vramDedicatedMb / 1024).toFixed(1)} GiB (${vramPct}%)</strong>
      </div>
      <div class="opt-metric">
        <span>EcoQoS Ativo</span>
        <strong>${plan.throttledCount} proc</strong>
      </div>
    </div>
    ${
      plan.standbyRecommended
        ? `<div class="callout"><div class="callout-body"><span class="callout-icon">${icons.info}</span><p class="callout-text"><strong>RAM livre abaixo de 4 GiB:</strong> considere fechar abas de navegador marcadas abaixo antes de iniciar o jogo.</p></div></div>`
        : ''
    }
    <div class="opt-list">${rowsHtml}</div>
    ${
      config.launch.closeOnPlay?.length
        ? `<div class="callout" style="margin-top:8px;"><div class="callout-body"><span class="callout-icon">${icons.info}</span><p class="callout-text"><strong>Fechamento automático salvo ao Jogar:</strong> ${esc(config.launch.closeOnPlay.join(', '))} (WM_CLOSE gracioso).</p></div><div class="callout-actions"><button type="button" class="btn sm ghost" data-action="optimizer-clear-autoclose">Limpar lista</button></div></div>`
        : ''
    }
    <div class="opt-modal-foot">
      <button type="button" class="btn sm ghost" data-action="optimizer-refresh"${optimizeLoading ? ' disabled' : ''}>${icons.refresh}<span>Reescanear</span></button>
      <button type="button" class="btn sm" data-action="optimizer-restore"${plan.throttledCount === 0 ? ' disabled' : ''}>Restaurar prioridades</button>
      <div style="flex:1"></div>
      <button type="button" class="btn sm ghost" data-action="close-optimizer">Fechar</button>
      <button type="button" class="btn sm primary" data-action="optimizer-apply"${optimizeApplying || selectedCount === 0 ? ' disabled' : ''}>
        ${icons.check}<span>Aplicar (${selectedCount})</span>
      </button>
    </div>`
}

async function main(): Promise<void> {
  mountShell()
  boot = await invoke<Bootstrap>('bootstrap')
  safeStartPending = !!boot.safeStartPending
  config = boot.config
  setSystemLanguage(boot.systemLanguage)
  setLanguage(config.language)
  syncShellTranslations()
  definitions = new Map(boot.definitions.map(def => [def.key, def]))
  qualityPresets = boot.presets ?? []

  await Promise.all([
    listen<ProcessStatus>('process-status', ({ payload }) => {
      const wasActive = !!process?.active
      process = payload
      if (process.active && !wasActive) resetLiveMetrics(process.kind)
      if (!process.active) {
        stopping = false
        telemetry.startedAt = null
        if (process.failed && process.message) {
          const refined = refineFailureNotice(process.message)
          setNotice(refined.text, true, refined.actions)
        } else {
          setNotice(process.message, process.failed)
        }
        if (process.kind === 'play') {
          void syncFromInGameF10()
          void invoke<boolean>('safe_start_status').then(pending => {
            safeStartPending = !!pending
            updateQuickGraphics()
          }).catch(() => {})
          void invoke<number>('restore_pc_optimizer').catch(() => {})
        }
      }
      updateChrome()
    }),
    listen<LogLine[]>('process-log', ({ payload }) => {
      const ts = formatTimestamp()
      const currentKind = process?.kind
      const stamped: StoredLogLine[] = payload.map(line => {
        ingestLogMetrics(line)
        const looksShader =
          currentKind === 'shaders' ||
          /^(?:PROGRESS |programs\s+\d+|containers\s+\d+|DXIL\s+|replaced\s+\d+)/i.test(line.text.trim())
        return {
          ...line,
          category: looksShader ? 'shaders' : 'game',
          timestamp: ts,
        }
      })
      logLines.push(...stamped)
      if (logLines.length > MAX_LOG_LINES) {
        logLines.splice(0, logLines.length - MAX_LOG_LINES)
      }
      updateConsoleFilterCounts()
      if (tab === 'Console') appendConsoleLines(stamped)
    }),
    listen<RuntimeProgress>('runtime-progress', ({ payload }) => {
      runtimeProgress = payload
      updateTopbarLiveChip()
      if (tab === 'Runtimes') drawRuntimeProgress()
    }),
    listen<UpdateProgress>('update-progress', ({ payload }) => {
      updateProgress = payload
      drawUpdateUi()
    }),
  ])

  applyThemeToDocument(config.theme)
  wireEvents()
  renderPane()
  void syncWindowMaxState()
  void applyUiScale()
  window.addEventListener('resize', () => {
    void syncWindowMaxState()
    void applyUiScale()
  })
  window.addEventListener('focus', () => {
    void syncFromInGameF10()
  })

  if (boot.notice) {
    setNotice(boot.notice + '\n' + boot.configPath, true)
  }

  void refreshReady()
  void syncFromInGameF10()
  void refreshBindings()
  if (config.paths.larpExe) {
    void refreshRuntimes(false)
  }
  drawUpdateUi()
  window.setTimeout(() => {
    void checkForUpdates(false)
  }, 1200)

  // First start: open PC Setup once so new users see the recommended fixes.
  let setupSeen = true
  try {
    setupSeen = localStorage.getItem('bta6.setupSeen') === '1'
    localStorage.setItem('bta6.setupSeen', '1')
  } catch {
    // No storage: skip the first-run jump.
  }
  if (!setupSeen) selectTab('Setup')
  else void refreshSetup()

  void invoke<VramPreflight | null>('vram_preflight')
    .then(result => {
      vramPreflight = result
      if (tab === 'Play') updateQuickGraphics()
    })
    .catch(() => {})

  void invoke<Hardware>('hardware_info')
    .then(result => {
      hardware = result
      if (tab === 'Play') {
        updateFactsBar()
        updateQuickGraphics()
      } else if (tab === 'Settings' && settingsTab === 'upscaling') {
        drawSettingsTabContent()
      }
      const meta = el('topbar-meta')
      if (meta && tab === 'Play') meta.textContent = getTopbarSubtitle()
    })
    .catch(error => setNotice(error, true))
}

void main().catch(error => setNotice(error, true))
