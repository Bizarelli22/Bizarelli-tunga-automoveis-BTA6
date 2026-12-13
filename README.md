# BTA6 — High-Efficiency D3D12 / HLE Compatibility Runtime

<p align="center">
  <img src="docs/bta6-cover.jpg" alt="BTA6 — Bizarelli Tunga Automóveis 6" width="420" />
</p>

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![Platform: Windows x64](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D6.svg)](#pré-requisitos)
[![Graphics: D3D12 SM 6.6 + DXR](https://img.shields.io/badge/Graphics-D3D12%20SM%206.6%20%2B%20DXR-E63946.svg)](#comparativo-técnico-e-gráfico)
[![Focus: 8 GB VRAM / RDNA 2](https://img.shields.io/badge/Focus-8%20GB%20VRAM%20%2F%20Low--RAM-2A9D8F.svg)](#perfis-automáticos-de-hardware-tier-0--tier-4)

Camada de compatibilidade e tradução **Direct3D 12 / HLE** em Rust (open-source, `GPL-3.0-or-later`), otimizada para **baixo consumo de RAM e VRAM**, **frame pacing livre de stutters em GPUs de 8 GB (especialmente AMD RDNA 2 / RX 6600)**, **deduplicação determinística de estruturas DXR/BVH** e **calibração temporal de qualidade visual no AMD FidelityFX FSR 3.1**.

> [!IMPORTANT]
> **Escopo do Projeto & Não-Afiliação:** Este repositório contém **exclusivamente código-fonte do runtime de interoperabilidade D3D12/HLE, scripts de perfil de hardware e documentação técnica** para pesquisa de arquitetura gráfica e engenharia de desempenho. **Nenhum executável de terceiros, mídia, chave, shader derivado ou ativo protegido por direitos autorais é incluído, hospedado ou distribuído aqui.** Projeto independente, sem afiliação a fabricantes de hardware ou publicadoras (ver [`NOTICE.md`](NOTICE.md)).

---

## Sumário

- [Comparativo Técnico e Gráfico](#comparativo-técnico-e-gráfico)
- [Otimizações de Arquitetura Implementadas](#otimizações-de-arquitetura-implementadas)
- [Como Instalar e Aplicar as Otimizações (Passo a Passo)](#como-instalar-e-aplicar-as-otimizações-passo-a-passo)
- [Perfis Automáticos de Hardware (Tier 0 – Tier 4)](#perfis-automáticos-de-hardware-tier-0--tier-4)
- [Configuração Gráfica Recomendada (`settings.ini` / `F10`)](#configuração-gráfica-recomendada-settingsini--f10)
- [Integração com Launchers Externos](#integração-com-launchers-externos)
- [Variáveis de Ambiente e Atalhos](#variáveis-de-ambiente-e-atalhos)
- [Otimização Avançada (PGO)](#otimização-avançada-pgo)
- [Apoie o Projeto](#apoie-o-projeto)
- [Licença e Créditos](#licença-e-créditos)

---

## Comparativo Técnico e Gráfico

### Bancada de Medição (Hardware de Referência)
- **CPU:** AMD Ryzen 7 5700X (8c/16t Zen 3)
- **GPU:** AMD Radeon RX 6600 **8 GB** (RDNA 2, SAM/ReBAR ON)
- **RAM:** 32 GB DDR4-3600 · **OS:** Windows 11 Pro x64
- **Carga de teste:** Perfil `series-s` · `1366×768` (escala 1:1 nativa) · **DXR / Ray Tracing ON** · **Texturas `full`** · **FSR 3.1.6 `ultra quality`** · cache quente · cena 3D complexa de mundo aberto com streaming contínuo

### 1. Evolução de Desempenho & Frame Pacing (Mesmo Hardware, Mesma Cena)

| Métrica (Cena 3D Contínua, DXR ON) | Baseline Anterior (sem Direct Heap / PGO antigo) | BTA6 Anterior (`6259733`) | **BTA6 Atual (`4b8f9d4` + PGO 3D limpo)** | Ganho Verificado |
| :--- | :---: | :---: | :---: | :---: |
| **Stutter (`> 50 ms`)** | `> 0.30%` | `0.0%` | **`0.0%`** | **Zero engasgos severos** |
| **Frame Máximo (pior pico)** | `> 90 ms` | `59.93 ms` | **`41.33 ms`** | **`-54%` vs. baseline / `-31%` vs. anterior** |
| **0.1% Low (FPS nativo)** | `~15.8 FPS` | `19.11 FPS` | **`24.77 FPS`** | **`+56.8%` vs. baseline** |
| **1% Low (FPS nativo)** | `~22.0 FPS` | `25.19 FPS` | **`28.94 FPS`** | **`+31.5%` vs. baseline** |
| **FPS Nativo (pré-FG)** | `~33–35 FPS` | `~35 FPS` | **`35.49 FPS` médio (`~70+ FPS` c/ FG 2x)** | **Estável com DXR ON** |
| **CPU `prep_ms` médio** | `5.81 ms` | `3.95 ms` | **`3.14–3.58 ms`** | **`-38%` a `-46%` no preparo CPU** |
| **RAM (Working Set)** | `~10.5–13+ GB` | `~8.9–9.1 GB` | **`~8.8–9.2 GB`** | **Estável em sessões `2h+`** |
| **VRAM (Pico / Pool RT em 8 GB)** | `~6.4–7.4 GB` | `~5.6 GB` (`RT 343 MB`) | **`~5.59 GB` (`RT 295 MB`, teto `5400 MB`)** | **Margem real contra paging WDDM** |
| **Rebuilds BLAS estáticos** | `5.888+` rebuilds GPU | `0` redundantes | **`0` redundantes** (`BLAKE3` + `pause_epoch`) | **`55.552+` dedups em 2h de sessão real** |
| **Erros / TDR / Hangs (`2h+`)** | Hang dirigindo rápido / paging `8.5 FPS` | `0` em QA curto | **`0` erros, `0` crashes, `0` stalls** | **Estabilidade contínua validada** |

```text
Comparativo Visual de Latência e Frame Pacing (menor é melhor):

CPU prep_ms (médio)
  Baseline anterior : █████████████████████████████  5.81 ms
  BTA6 Anterior     : ███████████████████▊           3.95 ms
  BTA6 Atual        : █████████████████▉             3.58 ms  (-38.4%)

Pior pico de frame (Max ms em cena 3D complexa, DXR ON)
  Baseline anterior : █████████████████████████████████████████████  >90 ms
  BTA6 Anterior     : ██████████████████████████████                 59.93 ms
  BTA6 Atual        : ████████████████████▋                          41.33 ms  (-31.0%)

Stutter > 50 ms (%)
  Baseline anterior : ██████████████████████████████  >0.300%
  BTA6 Atual        : ▏                               0.000%  (0 frames > 50 ms)
```

### 2. Comparativo Gráfico & Fidelidade Visual (Sem Downgrade Cego)

| Aspecto Visual | Comportamento Padrão em 8 GB | Comportamento no **BTA6** | Custo de Performance |
| :--- | :--- | :--- | :---: |
| **Qualidade de Texturas** | Frequentemente reduzida para `1 level down` sob pressão de VRAM | **`texture_detail = full`** mantido em 8 GB graças ao packing `64 KiB` + chunks `2 MiB` + orçamento `5400 MB` + dreno de heaps ociosos | **`0%` downgrade** |
| **Ray Tracing (GI & Sombras)** | Frequentemente desligado em placas de entrada | **DXR ON** (`global_illumination_quality = medium`, `directional_shadow_quality = medium`, `bvh_quality = low`) estável na RX 6600 | **`5.6 GB` VRAM pico** |
| **Rastro temporal de sombras (FSR 3.1)** | Sombras dinâmicas de objetos em movimento rápido deixam rastro no histórico temporal do FSR 3.1 | **FSR 3.1 KeyValue Anti-Ghosting** (`SHADING_CHANGE_SCALE=1.5`, `REACTIVE_SCALE=1.35`) reduz rastros preservando detalhes finos | **`0.00 ms` GPU** |
| **Prepass de transparência/vidro (AMD)** | Desativado em workarounds legados | **`LARP_AMD_GLASS_PREPASS=1`** ativo por padrão em RDNA 2/3 | Desprezível |
| **Transição de telas de carga** | Queda para tela preta entre imagens | **Ring Deck com embaralhamento Fisher-Yates + crossfade contínuo** (`0 B` retidos após entrada na cena) | **`0 B` em execução** |
| **Nitidez em movimento** | Motion blur mascara detalhes e amplifica artefatos temporais | **FSR `ultra quality` + RCAS `0.5` + `motion_blur = off` + `anti_lag = on`** | Imagem mais limpa |

### 3. Opções Testadas em Matriz A/B e Rejeitadas Propositalmente

Toda otimização no BTA6 passa por teste A/B controlado. As opções abaixo foram **mantidas desligadas por padrão** após provarem regressão real:

| Flag / Opção Testada | Resultado Medido vs. BTA6 Padrão | Decisão |
| :--- | :--- | :--- |
| `vrs_enabled = on` | `-0.58 FPS` em resoluções com gargalo de CPU/BVH, reduzindo nitidez periférica | **Desativada** |
| `LARP_RT_FAST_TRACE = all` | `-1.52 FPS` e `+43 MB` no pool de RT devido a rebuilds de BLAS dinâmicos mais pesados | **Desativada** |
| `LARP_TEX_BLOCK_MB = 16` | `-1.56 FPS`, **7× mais stutter** e pico de `224 ms` | **Desativada** |
| `LARP_KEEP_SRV_LAYOUT = 1` *(em `768p`)* | `-1.89 FPS` em resoluções onde o G-buffer cabe no Infinity Cache (`32 MB`) | **Opt-in OFF** *(útil em `1440p`/`4K`)* |
| `LARP_WAIT_SPIN_US = 50` | `-1.82 FPS` e `Max 64.28 ms` por contenção SMT em CPUs 8c/16t | **Opt-in OFF** |
| `LARP_JOIN_WAKE = 1` *(em 16t)* | `-1.58 FPS` médio por oversubscription em 16 threads | **Opt-in OFF** *(útil em `24+` threads)* |

---

## Otimizações de Arquitetura Implementadas

| Subsistema | Implementação no Código-Fonte | Benefício Direto |
| :--- | :--- | :--- |
| **RAM & Allocator** | **Windows SegmentHeap PE Manifest** + **Lazy `SEC_RESERVE`** para alocações `>= 16 MiB` + **DriverCache Working-Set Trimmer (120 s)** | Reduz fragmentação de commit privado e libera mapeamentos inativos do cache do driver de vídeo. |
| **VRAM (8 GB)** | **64 KiB Tiled Alias-Pool Packing (AMD RDNA)** + **2 MiB Reserved Geometry Chunks** + **`ownedslab` pressure-gated** (`16 MiB` → `8 MiB` sob pressão, drop off-lock) + **dreno de heaps RT `CardTilesFixed`** | Evita saturação de VRAM e paginação WDDM em sessões longas (`>1h`) em placas de 8 GB com DXR ativo. |
| **DXR / BVH** | **Deduplicação de BLAS estático re-hidratado via `BLAKE3` 64-bit** (`LARP_RT_REHYDRATE_DEDUP`) com **`pause_epoch`** + **Reuso de Index Buffers decodificados `format-53`** | Elimina dezenas de milhares de rebuilds redundantes mantendo reidratação limpa após transições de pausa. |
| **Streaming & CPU** | **Pool sharded `4` threads em `texevents`** (`LARP_TEXEVENT_THREADS`) + **Staging adaptativo `128 MiB` em `dstorage`** (`>=20 GB` RAM) + **retenção `60 s` em `staging`** + **`LARP_HEAP_DIRECT` auto-on** + **`LARP_SUBMIT_AHEAD=1`** | Paraleliza decodificação de texturas por endereço (FIFO estrito), reduz pop-in em alta velocidade e sobrepõe CPU/GPU. |
| **Upscaling FSR 3.1** | **API `FFX_API_CONFIGURE_DESC_TYPE_UPSCALE_KEYVALUE`** anti-ghosting + **Pause-Reset automático (`>= 250 ms`)** simultâneo em FSR 3.1 e FG 2x (`LARP_FSR_PAUSE_RESET`) | Reduz rastros de sombra em movimento e elimina dessincronia cromática em espelhos/reflexos ao despausar. |
| **Estabilidade** | **Serialização do `range_allocator` 16-bit (`LARP_RANGE_ALLOC_FIX`)**, **persistência de stacks em `stalls.log`**, **Zero-Binding/VB-IB Clamp**, **Pipeline `HOLD_STUCK` 180 s guard**, **`RUNTIME_ONLY` no warm manifest** | Elimina travamentos dirigindo em alta velocidade (validado em sessões `2h+` com `0` erros/stalls) e evita invalidação de cache. |

---

## Como Instalar e Aplicar as Otimizações (Passo a Passo)

### Pré-requisitos
- **Sistema:** Windows 10 ou Windows 11 (64-bit)
- **CPU:** x86-64 com AVX2 (ex.: AMD Ryzen 3000/5000/7000+ ou Intel 8ª geração+)
- **GPU:** Direct3D 12, Shader Model 6.6 e Hardware Ray Tracing (AMD RDNA 2/3/4 ou NVIDIA RTX) com driver atualizado
- **Ferramentas de build:** [Rust (`rustup`)](https://rustup.rs/) `1.88+` + Visual Studio Build Tools (**Desenvolvimento para desktop com C++** + Windows SDK)

### Passo 1 — Clonar o Repositório

```powershell
git clone https://github.com/Bizarelli22/Bizarelli-tunga-automoveis-BTA6.git
cd Bizarelli-tunga-automoveis-BTA6
```

### Passo 2 — Compilar o Runtime Otimizado

Build padrão compatível com qualquer CPU x86-64 moderna:
```powershell
cargo build --release -p larp
```

**Recomendado (máximo desempenho para a sua CPU — habilita instruções nativas da sua arquitetura):**
```powershell
$env:RUSTFLAGS = "-C target-cpu=native"
cargo build --release -p larp
```

O executável é gerado em `target\release\` (você pode copiá-lo para a raiz do projeto como `bta6.exe` se preferir — o `PLAY_BTA6.ps1` detecta automaticamente o binário na raiz ou em `target\release\`).

### Passo 3 — Executar com o Launcher Portátil (`PLAY_BTA6.ps1`)

O [`PLAY_BTA6.ps1`](PLAY_BTA6.ps1) aplica **todas as otimizações verificadas automaticamente**, detecta seu hardware (Tier 0–4) e, na primeira execução, baixa com verificação SHA-256 **exclusivamente os SDKs oficiais dos fabricantes** (`Microsoft Direct3D 12 Agility SDK` via NuGet e `AMD FidelityFX FSR` via GPUOpen):

```powershell
powershell -ExecutionPolicy Bypass -File .\PLAY_BTA6.ps1 -Target "D:\Pasta\Do\ExecutavelAlvo"
```

- Você pode apontar `-Target` diretamente para o `.exe` ou para a pasta que o contém (o script localiza o executável principal automaticamente e memoriza o caminho em `bta6_target_path.txt`, ignorado pelo Git).
- Nas próximas execuções, basta rodar:

```powershell
powershell -ExecutionPolicy Bypass -File .\PLAY_BTA6.ps1
```

> [!NOTE]
> - **Primeira execução:** a tradução e compilação inicial de shaders e pipelines leva alguns minutos e fica gravada em `bta6_cache\`. As inicializações seguintes reutilizam o cache quente e abrem rapidamente.
> - **Overrides locais de shaders (opcional):** o repositório não distribui nem baixa shaders de terceiros; caso você utilize overrides próprios, basta colocá-los em `shader-replace\` ao lado do executável.

#### Parâmetros úteis do `PLAY_BTA6.ps1`

| Parâmetro | Exemplo / Efeito |
| :--- | :--- |
| `-Target "<caminho>"` | Caminho para o executável alvo ou sua pasta (alias `-Game` aceito por retrocompatibilidade). |
| `-Tier auto\|0\|1\|2\|3\|4` | Força um perfil de orçamento de VRAM/RAM (padrão: `auto`). |
| `-Resolution 1920x1080` | Define resolução de saída. Resoluções não-padrão (como `1366x768` ou ultrawide) ativam `LARP_ULTRAWIDE=1` automaticamente para escala 1:1. |
| `-NativeOnly` | Desliga Frame Generation (`LARP_FRAME_GENERATION=off`). |
| `-Console series-s\|series-x` | Sobrescreve o perfil de alocação escolhido pelo Tier. |
| `-DataDir "<pasta>"` / `-CacheDir "<pasta>"` | Redireciona dados/configurações e cache de shaders (padrão portátil: `bta6_data\` e `bta6_cache\` na pasta do script). |
| `-DryRun` | Exibe hardware detectado, orçamento calculado e variáveis de ambiente sem iniciar o executável. |

---

## Perfis Automáticos de Hardware (Tier 0 – Tier 4)

O [`PLAY_BTA6.ps1`](PLAY_BTA6.ps1) lê a VRAM real de 64 bits no registro do driver de vídeo (evitando o limite de 4 GB do WMI), RAM total e threads lógicos para ajustar os orçamentos:

| Tier | VRAM Detectada | Perfil | `card-budget` | `stream-budget` | `arena-keep` | `dstorage-workers` | Resolução Padrão |
| :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **Tier 0** | `<= 4.5 GB` | `series-s` | `3200 MB` | `1280 MB` | `16 MB` | até `4` | `1280×720` |
| **Tier 1** | `4.6 – 6.9 GB` | `series-s` | `4600 MB` | `1600 MB` | `24 MB` | até `6` | Nativa (`<=768p`) ou `720p` |
| **Tier 2** | **`7.0 – 9.5 GB` (ex.: RX 6600 8 GB)** | **`series-s`** | **`5400 MB`** | **`2048 MB`** | **`32 MB`** | até `6` | Nativa (`<=900p`) ou `720p` |
| **Tier 3** | `9.6 – 13.5 GB` | `series-s` | `78%` VRAM (`7600–9200 MB`) | `3072 MB` | `64 MB` | até `8` | Nativa (`<=1080p`) ou `1080p` |
| **Tier 4** | `>= 13.6 GB` | `series-x` (`>=28 GB` RAM) | `80%` VRAM (`11500–14000 MB`) | `4096 MB` | `128 MB` | até `8` | Nativa do monitor |

> [!TIP]
> **Guardrail para sistemas com `<= 18 GB` de RAM:** nos Tiers `>= 2`, o launcher limita automaticamente `arena-keep = 16 MB` e `stream-budget = 1536 MB` para evitar pressão excessiva no arquivo de paginação (pagefile) do Windows.

---

## Configuração Gráfica Recomendada (`settings.ini` / `F10`)

Na primeira execução, o runtime cria automaticamente `<pasta_data>\<title_id>\settings.ini`. Você pode ajustar todas as opções **ao vivo apertando `F10`** ou copiar o preset pronto em **[`docs/settings.recommended-8gb.ini`](docs/settings.recommended-8gb.ini)**:

```ini
[picture]
frame_rate = 60
upscaler = fsr
upscaler_mode = ultra quality
upscaler_sharpening = 0.5
frame_generation = 2x
frame_generator = fsr
anti_lag = on
texture_detail = full
motion_blur = off

[untested]
directional_shadow_quality = medium
global_illumination_quality = medium
local_shadow_quality = low
reflection_quality = low
bvh_quality = low
```

- **Placas NVIDIA RTX:** altere para `upscaler = dlss`, `frame_generator = dlss`, `anti_lag = default` e `reflex = on` (e baixe os SDKs oficiais NVIDIA via `.\scripts\get-runtimes.ps1 -Components D3D12,DLSS,Streamline,FSR`).
- **Placas 12 GB / 16+ GB VRAM:** é possível elevar `reflection_quality`, `local_shadow_quality` e `bvh_quality` para `medium`/`high` ao vivo pelo menu `F10`.

---

## Integração com Launchers Externos

Caso você execute o binário compilado através de um gerenciador/launcher de terceiros que não leia variáveis automaticamente, configure este conjunto de variáveis de ambiente no perfil do runner:

```powershell
$env:LARP_HEAP_DIRECT              = "1"
$env:LARP_SUBMIT_AHEAD             = "1"
$env:LARP_PRELOAD_NO_DEPTH         = "drawn"
$env:LARP_UPLOAD_HEAP_RETAIN       = "0"
$env:LARP_AMD_GLASS_PREPASS        = "1"
$env:LARP_FSR_SHADING_CHANGE_SCALE = "1.5"
$env:LARP_FSR_REACTIVE_SCALE       = "1.35"
$env:LARP_ARENA_KEEP               = "32"      # 16 para <=18 GB RAM
$env:LARP_DSTORAGE_WORKERS         = "6"
$env:LARP_FRAME_RATE               = "60"
```

Argumentos de execução recomendados para GPUs 8 GB (Tier 2):
```text
run "<caminho_do_executavel_alvo>" --execute --console series-s --stream-budget 2048 --card-budget 5400
```

---

## Variáveis de Ambiente e Atalhos

### Variáveis Principais do BTA6 (todas reversíveis sem recompilar)

| Variável | Padrão no `PLAY_BTA6.ps1` | Função e Faixa Segura |
| :--- | :---: | :--- |
| `LARP_HEAP_DIRECT` | `1` | Upload heap direto na GPU (fallback automático se não houver ReBAR/SAM). |
| `LARP_SUBMIT_AHEAD` | `1` | Pipelining de submissão de command lists CPU→GPU. |
| `LARP_RT_REHYDRATE_DEDUP` | `1` *(padrão no binário)* | Deduplicação determinística `BLAKE3` de BLAS estático re-hidratado (`0` desliga). |
| `LARP_FSR_SHADING_CHANGE_SCALE` | `1.5` | Sensibilidade do FSR 3.1 a mudança de sombreamento (faixa segura: `1.0`–`2.0`). |
| `LARP_FSR_REACTIVE_SCALE` | `1.35` | Escala da máscara reativa do FSR 3.1 (faixa segura: `1.0`–`1.6`). |
| `LARP_FSR_VELOCITY_FACTOR` | *(padrão AMD)* | Fator de velocidade no upscaler FSR 3.1 (clamp `0.0`–`1.0`). |
| `LARP_FSR_ACCUMULATION_PER_FRAME` | *(padrão AMD)* | Limite de acumulação temporal por frame no FSR 3.1. |
| `LARP_FSR_MIN_DISOCCLUSION` | *(padrão AMD)* | Limiar mínimo de desoclusão no FSR 3.1. |
| `LARP_PRELOAD_NO_DEPTH` | `drawn` | Reduz trabalho redundante de preload mantendo pipelines efetivamente desenhados. |
| `LARP_AMD_GLASS_PREPASS` | `1` | Habilita prepass de transparência/vidro em GPUs AMD. |
| `LARP_FSR_PAUSE_RESET` | `1` *(padrão no binário)* | Força 1 frame de reset temporal (FSR 3.1 + FG + `pause_epoch` de BLAS) ao retornar de pausas `>= 250 ms` (`0` desliga). |
| `LARP_RANGE_ALLOC_FIX` | `1` *(padrão no binário)* | Serializa o alocador 16-bit de streaming para evitar travamentos em alta velocidade (`0` desliga). |
| `LARP_COPY_SLAB` | `1` *(padrão no binário)* | Alocação em slabs pressure-gated para `ownedslab` (`0` desliga). |
| `LARP_TEXEVENT_THREADS` | `4` *(em `>=8` threads)* | Shards de decodificação de texturas FIFO por endereço (`1`–`8`). |
| `LARP_DSTORAGE_STAGING_MB` | `128` *(em `>=20 GB` RAM)* | Tamanho do staging DirectStorage em MiB (`16`–`1024`). |
| `LARP_KEEP_SRV_LAYOUT` | `0` *(opt-in)* | Preserva layout `SHADER_RESOURCE` (DCC/HTILE) para testes em `1440p`/`4K` (`1` ativa). |
| `LARP_JOIN_WAKE` | `0` *(opt-in)* | Acorda workers do task-graph em joins (`report`, `1`, `all`; indicado para CPUs `24+` threads). |
| `LARP_WAIT_SPIN_US` | `0` *(opt-in)* | Janela de spin antes de `WaitForSingleObject` (`0`–`200` µs). |

### Atalhos Ao Vivo do Runtime

- **`F9`:** HUD de telemetria (FPS, frametime, RAM, VRAM, pools DXR)
- **`F10`:** menu ao vivo de gráficos, upscaling e mapeamento de controles
- **`Alt+Enter`:** alternar tela cheia sem bordas / janela
- **`F5` / `F6` / `F7` / `F8` / `[` `]`:** alternância de modos de câmera, trava de cursor e sensibilidade de mira

---

## Otimização Avançada (PGO)

O runtime inclui saída graciosa via `WM_CLOSE` com suporte nativo a **Profile-Guided Optimization (`cfg(pgo_gen)`)**:

1. **Instrumentar:** `RUSTFLAGS="-C target-cpu=native -C profile-generate=<pasta_profraw> --cfg pgo_gen" cargo build --release -p larp`
2. **Coletar perfil:** execute 2–3 minutos de carga 3D representativa e feche a janela normalmente pelo `X` (dispara o flush limpo de `.profraw`).
3. **Mesclar:** `llvm-profdata merge -o bta6.profdata <pasta_profraw>\*.profraw`
4. **Compilar build final:** `RUSTFLAGS="-C target-cpu=native -C profile-use=<caminho>\bta6.profdata" cargo build --release -p larp`

---

## Apoie o Projeto

Este runtime é mantido de forma independente e open-source. Se as otimizações ajudaram a melhorar o desempenho na sua máquina e você quiser apoiar o desenvolvimento contínuo e futuras atualizações (de forma totalmente voluntária):

- **LivePix:** https://livepix.gg/bizarelli
- **Chave Pix (aleatória):** `58b8280d-4fef-415c-a23b-ecebdd71267a`

<p>
  <img src="docs/pix-qr.png" alt="QR Code Pix BTA6" width="200" />
</p>

---

## Licença e Créditos

Licenciado sob **GPL-3.0-or-later** (ver [`LICENSE`](LICENSE), [`NOTICE.md`](NOTICE.md) e [`CHANGELOG.md`](CHANGELOG.md)).

Construído sobre fundações open-source GPL-3.0-or-later da comunidade de camadas de compatibilidade D3D12/HLE, workarounds AMD RDNA, gerenciamento de memória/pipelines e bibliotecas third-party sob suas respectivas licenças.
