export type Values = Record<string, string>
export type Language =
  | 'auto'
  | 'en'
  | 'zh-CN'
  | 'zh-TW'
  | 'es'
  | 'pt-BR'
  | 'fr'
  | 'de'
  | 'ru'
  | 'it'
  | 'pl'
  | 'tr'
  | 'ko'
export type Tab = 'Play' | 'Settings' | 'Saves' | 'Mods' | 'Setup' | 'Runtimes' | 'Console'
export type ProcessKind = 'play' | 'shaders' | 'profile'
export type SettingsTab = 'graphics' | 'upscaling' | 'keybinds' | 'game' | 'advanced'
export type SprintMode = 'click' | 'hold' | 'tap' | 'holda'
export type PromptStyle = 'auto' | 'keys' | 'xbox' | 'playstation'
export type AutoCenterMode = 'auto' | 'off' | 'on'
export type LogFilter = 'all' | 'game' | 'shaders'
export type PresetId = 'biza' | 'ember' | 'obsidian' | 'paper' | 'zinc' | 'chalk' | 'ink'
export type BackendPresetId = 'biza' | 'ember' | 'obsidian' | 'paper' | 'zinc' | 'chalk'

export interface Paths {
  gameDir: string
  larpExe: string
  dataDir: string
  cacheDir: string
  bindings: string
  shaderReplace: string
}

export interface LaunchOptions {
  console: string
  resolution: string
  skipIntro: boolean
  streamBudget: number | null
  cardBudget: number | null
  keptMipsMb: number | null
  ultimateEdition: boolean
  viceCityPack: boolean
  dlssPreset: string
  dlssInt8: string
  rt: string
  mipBias: number | null
  subrenderWorkers: number
  lazyPipelines: boolean
  perfOverlay: boolean
  hidePipelineBanner: boolean
  autoMinimize: boolean
  gameLanguage: string
  ultrawide: boolean
  allowTearing: boolean
  vsync: boolean
  asyncCompute: boolean
  graphicsBackend: 'd3d12' | 'vulkan'
  hostWaveMode: 'auto' | '32'
  weatherFix: boolean
  dsTriggers: boolean
  dsTriggerStrength: string
  dsLightbar: string
  dsHaptics: boolean
  dstorageCacheGb: number | null
  useMfgUnlocker: boolean
  mfgUnlocker: string
  autoOptimizeOnPlay: boolean
  closeOnPlay: string[]
  bgFpsCap: number | null
}

export interface VramPreflight {
  dedicatedMb: number
  budgetMb: number
  currentUsageMb: number
  externalUsedMb: number
  headroomMb: number
  status: 'ok' | 'tight' | 'critical'
}

export interface Theme {
  preset: string
  colors: Values
}

export interface Config {
  paths: Paths
  launch: LaunchOptions
  theme: Theme
  language: Language
}

export type ImpactLevel = 'none' | 'low' | 'medium' | 'high' | 'very_high'

export interface SettingImpact {
  cpu: ImpactLevel
  gpu: ImpactLevel
  vram: ImpactLevel
  ram: ImpactLevel
}

export interface QualityPreset {
  id: 'low' | 'medium' | 'high' | 'ultra'
  label: string
  description: string
  values: Values
}

export interface Definition {
  key: string
  label: string
  description: string
  choices: string[]
  defaultDetail: string | null
  advanced: boolean
  launchOnly: boolean
  when: 'now' | 'reset' | 'start'
  impact: SettingImpact
}

export interface LauncherSyncPayload {
  resolution: string | null
  restartRequired: boolean
  restartKeys: string[]
}

export interface SettingsAuditReport {
  duplicateKeys: string[]
  riskyIssues: string[]
  fixable: boolean
}

export interface Bootstrap {
  appVersion: string
  systemLanguage: Exclude<Language, 'auto'>
  config: Config
  configPath: string
  defaultLaunch: LaunchOptions
  definitions: Definition[]
  presets: QualityPreset[]
  notice: string | null
  safeStartPending: boolean
}

export type UpdateTarget = 'launcher' | 'engine' | 'both'

export interface UpdateInfo {
  currentVersion: string
  latestVersion: string
  updateAvailable: boolean
  online: boolean
  offlineReason: string | null
  noReleaseYet: boolean
  launcherOutdated: boolean
  launcherLocalSha256: string | null
  launcherRemoteSha256: string | null
  engineOutdated: boolean
  engineExists: boolean
  engineLocalSha256: string | null
  engineRemoteSha256: string | null
  releaseName: string
  releaseUrl: string
  notes: string
  assetUrl: string | null
  assetSize: number | null
  checksumsUrl: string | null
  source?: string
}

export interface UpdateProgress {
  stage: string
  message: string
  bytes: number
  total: number | null
}

export interface Hardware {
  gpu: string | null
  vendorId: number
  vendor: 'amd' | 'nvidia' | 'intel' | 'other'
  vramBytes: number | null
  ramBytes: number | null
  logicalCores: number
  os: string
  recommendedConsole: string
  recommendedUpscaler: string
  recommendedStreamMb: number
}

export interface ProcessStatus {
  kind: ProcessKind
  active: boolean
  message: string
  done: number | null
  total: number | null
  failed: boolean
}

export interface LogLine {
  source: string
  text: string
}

export interface StoredLogLine extends LogLine {
  category: 'game' | 'shaders'
  timestamp: string
}

export type RuntimeTier = 'required' | 'recommended' | 'optional' | 'not_needed'

export interface Package {
  id: string
  title: string
  detail: string
  folder: string
  status: 'Verified' | 'Installed' | 'Missing'
  tier: RuntimeTier
  tierReason: string
  missing: string[]
  mismatched: string[]
}

export interface RuntimeProgress {
  id: string
  message: string
  bytes: number
  total: number | null
}

export interface ModEntry {
  id: string
  name: string
  kind: string
  description: string
  enabled: boolean
  path: string
  builtin: boolean
}

export type QolDriveStyle = 'normal' | 'fast' | 'cautious'
export type QolTriggerMode = 'tap' | 'hold' | 'double_tap'

export interface QolConfig {
  installed: boolean
  enabled: boolean
  showNotifications: boolean
  holdThresholdMs: number
  doubleTapMs: number
  phoneAutoPilot: boolean
  autoPilotStyle: QolDriveStyle
  autoPilotSpeedKmh: number
  autoPilotWanderFallback: boolean
  autoPilotKey: string
  autoPilotTrigger: QolTriggerMode
  cruiseControl: boolean
  cruiseKey: string
  doorLockEnabled: boolean
  doorLockKey: string
  windowsEnabled: boolean
  windowsKey: string
  keepEngineOnExit: boolean
  exitVehicleKey: string
  indicatorsEnabled: boolean
  indicatorLeftKey: string
  indicatorRightKey: string
  hazardKey: string
  walkToggleEnabled: boolean
  walkKey: string
  protectVehicle: boolean
}

export interface PathCheckState {
  state: 'ok' | 'missing' | 'optional' | 'error'
  detail: string
}

export interface ShaderStats {
  translated: number | null
  total: number | null
  cached: number | null
  pipelines: number | null
}

export interface LiveTelemetry {
  startedAt: number | null
  fps: number | null
  frameMs: number | null
}

export type HoldToggleMode = 'hold' | 'toggle'
export type VehicleShiftConfirmMode = 'auto' | 'on' | 'off'
export type MenuSideButtonsMode = 'confirm' | 'tabs' | 'bindings'

export interface Bindings {
  sensitivity: number
  nativeAim: boolean
  aimSensitivity: number
  aimAdsScale: number
  vehicleSensScale: number
  firstPersonSensScale: number
  aimMode: HoldToggleMode
  crouchMode: HoldToggleMode
  invertY: boolean
  menuMouse: boolean
  wasdMenuNav: boolean
  vehicleShiftConfirm: VehicleShiftConfirmMode
  menuSideButtons: MenuSideButtonsMode
  showAltPrompt: boolean
  holdThresholdMs: number
  prompts: PromptStyle
  keyboardDriving: boolean
  vehicleAutoCenter: AutoCenterMode
  nativeActions: boolean
  wheelWeaponSwitch: boolean
  sprintMode: SprintMode
  keys: Record<string, string[]>
}

export interface BindingsPayload {
  path: string
  exists: boolean
  bindings: Bindings
}

export interface SetupCheck {
  id: string
  title: string
  status: 'ok' | 'warn' | 'bad' | 'info'
  detail: string
  fix?: string | null
  admin: boolean
  reboot: boolean
}

export interface SaveSource {
  dataDir: string
  label: string
  slots: number
  newest: number
  alreadyActive: boolean
}

export interface OptimizeCandidate {
  image: string
  name: string
  category: string
  reason: string
  processCount: number
  memoryMb: number
  defaultSelected: boolean
  defaultMode: 'ecoqos' | 'close'
}

export interface OptimizePlan {
  freeRamMb: number
  totalRamMb: number
  vramDedicatedMb: number
  vramBudgetMb: number
  vramPressure: boolean
  standbyRecommended: boolean
  throttledCount: number
  candidates: OptimizeCandidate[]
}

export interface OptimizeAction {
  image: string
  mode: 'ecoqos' | 'close'
}

export interface OptimizeOutcome {
  throttledPids: number
  closedWindows: number
  skippedProtected: number
  summary: string
}

export interface PrefetchReport {
  filesTouched: number
  bytesWarmed: number
  elapsedMs: number
  skippedReason: string | null
}
