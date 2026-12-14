# BTA6 — High-Efficiency D3D12 / HLE Compatibility Runtime

<p align="center">
  <img src="docs/bta6-cover.jpg" alt="BTA6 — Bizarelli Tunga Automóveis 6" width="420" />
</p>

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![Platform: Windows x64](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D6.svg)](#guia-rápido-de-instalação-passo-a-passo-para-iniciantes)
[![Graphics: D3D12 SM 6.6 + DXR](https://img.shields.io/badge/Graphics-D3D12%20SM%206.6%20%2B%20DXR-E63946.svg)](#comparativo-técnico-e-gráfico-atualizado)
[![Focus: Universal 6–24 GB VRAM / Native FPS](https://img.shields.io/badge/Focus-Universal%206--24%20GB%20VRAM%20%2F%20Native%20FPS-2A9D8F.svg)](#comparativo-técnico-e-gráfico-atualizado)

Camada de compatibilidade e tradução **Direct3D 12 / HLE** em Rust (open-source, `GPL-3.0-or-later`), projetada para entregar **mais FPS nativo real (sem depender de Frame Generation)**, **estabilidade de VRAM universal em placas de 6 GB a 24+ GB (AMD, NVIDIA e Intel)**, **texturas em qualidade total (`full`) sem downgrade cego**, **otimização multi-vendor de shaders (`T-GRAAL-10`)** e **transições de pausa limpas sem artefatos em vidros ou flash de iluminação**.

> [!IMPORTANT]
> **Aviso Legal & Escopo Clean-Room:** Este repositório contém **exclusivamente o código-fonte do runtime de interoperabilidade D3D12/HLE, o launcher portátil e a documentação técnica**. **Nenhum executável de terceiros, arquivo proprietário, chave, mídia ou ativo protegido por direitos autorais é incluído, hospedado ou distribuído aqui.** Você deve fornecer seus próprios arquivos locais legalmente obtidos. Projeto independente, sem afiliação a fabricantes de hardware ou publicadoras (ver [`NOTICE.md`](NOTICE.md)).

---

## Guia Rápido de Instalação (Passo a Passo para Iniciantes)

Não precisa ser programador para usar o BTA6. Siga os passos na ordem abaixo — na primeira vez leva cerca de 10 minutos; depois, para jogar ou atualizar, leva poucos segundos.

### O que você precisa baixar antes de começar (100% gratuito e oficial)

1. **Driver da sua placa de vídeo atualizado:** [AMD Adrenalin](https://www.amd.com/pt/support), [NVIDIA GeForce](https://www.nvidia.com/pt-br/drivers/) ou [Intel Arc](https://www.intel.com.br/content/www/br/pt/download-center/home.html).
2. **Git para Windows:** baixe em [git-scm.com/download/win](https://git-scm.com/download/win) e instale clicando em *Next* até concluir.
3. **Rust (`rustup`):** baixe em [rustup.rs](https://rustup.rs/) e execute o instalador (pressione `Enter` na opção padrão `1`).
4. **Visual Studio Build Tools (compilador C++ do Windows):** baixe em [visualstudio.microsoft.com/visual-cpp-build-tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) e marque apenas a caixinha **"Desenvolvimento para desktop com C++"** (isso inclui o Windows SDK).

> [!TIP]
> **Requisitos mínimos recomendados:** Windows 10 ou 11 (64-bit) · CPU x86-64 com AVX2 (Ryzen 3000/5000/7000+ ou Intel 8ª geração+) · GPU com Direct3D 12 SM 6.6 + Ray Tracing por hardware (AMD RX 6000/7000/9000, NVIDIA RTX 20/30/40/50 ou Intel Arc) · 16 GB+ de RAM (32 GB recomendado para sessões longas).

---

### Passo 1 — Baixar a base do runtime (BTA6)

Abra o **PowerShell** (clique no menu Iniciar, digite `PowerShell` e abra), escolha a pasta onde deseja instalar (exemplo: `D:\BTA6`) e cole os comandos abaixo:

```powershell
mkdir D:\BTA6 -ErrorAction SilentlyContinue
cd D:\BTA6
git clone https://github.com/Bizarelli22/Bizarelli-tunga-automoveis-BTA6.git
cd Bizarelli-tunga-automoveis-BTA6
```

---

### Passo 2 — Compilar o executável otimizado para o seu PC

Ainda no PowerShell, dentro da pasta `Bizarelli-tunga-automoveis-BTA6`, execute:

```powershell
$env:RUSTFLAGS = "-C target-cpu=native"
cargo build --release -p larp
```

- Aguarde a compilação terminar (na primeira vez leva de 3 a 6 minutos, dependendo do processador).
- O executável otimizado será gerado automaticamente dentro de `target\release\`.

---

### Passo 3 — Instalar e rodar pelo Launcher Portátil (`PLAY_BTA6.ps1`)

O próprio projeto já traz o launcher [`PLAY_BTA6.ps1`](PLAY_BTA6.ps1), que:
- detecta automaticamente sua placa de vídeo e RAM (Tier 0 a Tier 4);
- baixa automaticamente (com verificação de integridade SHA-256) os SDKs oficiais da Microsoft (`Direct3D 12 Agility SDK`) e da AMD (`FidelityFX FSR`);
- aplica todas as otimizações validadas do BTA6 sem precisar configurar nada manualmente.

Na **primeira vez**, informe onde está a pasta dos seus arquivos locais com `-Target`:

```powershell
powershell -ExecutionPolicy Bypass -File .\PLAY_BTA6.ps1 -Target "D:\Caminho\Para\Sua\PastaAlvo"
```

- O launcher memoriza o caminho em `bta6_target_path.txt` (arquivo local ignorado pelo Git).
- **Para jogar nas próximas vezes**, basta rodar:

```powershell
powershell -ExecutionPolicy Bypass -File .\PLAY_BTA6.ps1
```

> [!NOTE]
> - **Primeira abertura:** a compilação inicial de shaders leva alguns minutos e fica salva em `bta6_cache\`. Nas próximas aberturas o cache já estará pronto e entra em segundos.
> - **Placas NVIDIA RTX:** se quiser usar DLSS em vez de FSR, rode uma única vez `.\scripts\get-runtimes.ps1 -Components D3D12,DLSS,Streamline,FSR` e selecione `upscaler = dlss` no menu `F10`.
> - **Atalhos dentro do jogo:** aperte **`F10`** para abrir o menu gráfico ao vivo, **`F9`** para ver FPS/VRAM/RAM e **`Alt+Enter`** para alternar tela cheia.

---

### Passo 4 — Como atualizar o BTA6 quando sair versão nova

Sempre que houver uma atualização aqui no GitHub, você **não perde seus saves nem seu cache**. Basta abrir o PowerShell na pasta `Bizarelli-tunga-automoveis-BTA6` e rodar estes 3 comandos:

```powershell
git pull origin main
$env:RUSTFLAGS = "-C target-cpu=native"
cargo build --release -p larp
```

Pronto — depois é só executar `.\PLAY_BTA6.ps1` normalmente.

---

### Passo 5 (Opcional) — Usar em um Launcher Gráfico Externo

Se você prefere usar um launcher gráfico de terceiros em vez do `PLAY_BTA6.ps1`:

1. Aponte o executável customizado do launcher para o binário gerado em `target\release\` (você pode copiá-lo para a pasta de runners do seu launcher).
2. As principais otimizações desta versão (`LARP_AUTO_CARD_HEADROOM`, `LARP_ALLOCATOR_TRIM`, `LARP_COPIES_LRU_EVICT`, `LARP_HOST_FLOAT=63`, `LARP_FSR_PAUSE_RESET`, `LARP_RANGE_ALLOC_FIX` e `texheap` adaptativo `32/64/128 MiB`) **já vêm ligadas por padrão direto no executável**, sem precisar passar `--card-budget` manual.
3. Para extrair ainda mais desempenho em launchers externos, adicione estas variáveis opcionais no perfil do runner:

```powershell
$env:LARP_HEAP_DIRECT              = "1"
$env:LARP_SUBMIT_AHEAD             = "1"
$env:LARP_PRELOAD_NO_DEPTH         = "drawn"
$env:LARP_AMD_GLASS_PREPASS        = "1"
$env:LARP_FSR_SHADING_CHANGE_SCALE = "1.5"
$env:LARP_FSR_REACTIVE_SCALE       = "1.35"
```

---

### Configuração Gráfica Recomendada (`settings.ini` / Menu `F10`)

Você pode ajustar tudo ao vivo pelo **`F10`** ou copiar o preset pronto de **[`docs/settings.recommended-8gb.ini`](docs/settings.recommended-8gb.ini)** para `<pasta_data>\<title_id>\settings.ini`:

```ini
[picture]
frame_rate = 60
upscaler = fsr
upscaler_mode = ultra quality
upscaler_sharpening = 0.1
frame_generation = off
anti_lag = on
texture_detail = full
motion_blur = off

[untested]
global_illumination_quality = high
reflection_quality = high
bvh_quality = medium
ssro_sample_count = 4
```

- **Por que `frame_generation = off` e `upscaler_sharpening = 0.1`?** Prioriza fluidez real nativa sem *ghosting* artificial nem serrilhado excessivo (*ringing*) em paredes lisas e reflexos. Se preferir fluidez extra em telas 60–144 Hz, você pode ativar `frame_generation = 2x` pelo `F10` a qualquer momento.
- **Placas NVIDIA RTX:** troque `upscaler = dlss`, `anti_lag = default` e `reflex = on`.
- **Nota sobre `global_illumination_quality = ultra`:** no perfil `series-s`, o nível `ultra` pode causar vazamento azulado de luz em interiores; mantenha em `high`.

---

## Apoie o Projeto

Este runtime é mantido de forma independente, gratuita e open-source. Se o BTA6 melhorou a fluidez e a qualidade gráfica no seu PC e você quiser apoiar novas otimizações e atualizações contínuas (de forma totalmente voluntária):

- **LivePix:** https://livepix.gg/bizarelli
- **Chave Pix (aleatória):** `58b8280d-4fef-415c-a23b-ecebdd71267a`

<p>
  <img src="docs/pix-qr.png" alt="QR Code Pix BTA6" width="200" />
</p>

---

## Comparativo Técnico e Gráfico Atualizado

### Bancada de Medição (Hardware de Referência — Piso 8 GB)
- **CPU:** AMD Ryzen 7 5700X (8c/16t Zen 3)
- **GPU:** AMD Radeon RX 6600 **8 GB** (RDNA 2, SAM/ReBAR ON)
- **RAM:** 32 GB DDR4-3600 · **OS:** Windows 11 Pro x64
- **Carga de teste:** Perfil `series-s` · `1366×768` (1:1 nativo) · **DXR / Ray Tracing ON (`GI=high`, `Refl=high`, `BVH=medium`, `SSRO=4`)** · **Texturas `full`** · **FSR 3.1 `ultra quality`, `sharpening=0.1`** · **`FG=off` (100% FPS nativo)** · **SEM `--card-budget` manual** · cache quente em cena 3D aberta contínua (180 s pareados A/B).

### 1. Evolução de Desempenho Nativo (`FG=off`) & Estabilidade

| Métrica (Cena 3D Contínua, DXR ON, `FG=off`) | Baseline Inicial (`ad46860`) | Fase 1C (`16cbd7b`) | **BTA6 Atual (`51260fd` — T-GRAAL-10 + Fix Pause)** | Ganho Verificado |
| :--- | :---: | :---: | :---: | :---: |
| **FPS Médio Nativo (`FG=off`)** | `35.60 FPS` | `38.37 FPS` | **`39.13 FPS`** | **`+3.53 FPS` (`+9.9%` nativo real, `CI95% [+0.46, +1.07]`)** |
| **FPS Mediano (`p50`)** | `34.90 FPS` | `37.46 FPS` | **`38.43 FPS`** | **`+3.53 FPS` (`+10.1%`)** |
| **1% Low (FPS nativo)** | `25.46 FPS` | `28.59 FPS` | **`29.43 FPS`** | **`+3.97 FPS` (`+15.6%`)** |
| **0.1% Low (FPS nativo)** | `18.64 FPS` | `23.54 FPS` | **`24.18 FPS`** | **`+5.54 FPS` (`+29.7%`)** |
| **Stutter (`> 50 ms`)** | `> 0.25%` | `0.095%` | **`0.085%`** | **Frame pacing estável sem travamentos** |
| **Pico Máximo de Frame** | `> 90 ms` | `62.85 ms` | **`56.86 ms`** | **`-37%` vs. baseline** |
| **Peak RSS / Private Commit (3 min stress)** | `9.802 / 17.023 MB` | `9.802 / 17.023 MB` | **`9.304 / 16.375 MB`** | **`-498 MB` RSS / `-648 MB` Commit** |
| **VRAM em 8 GB (sem `--card-budget`)** | `6.373+ MB` (risco de paging `8 FPS`) | **`5.974 MB` (`64 MiB texheap`)** | **`~5.97 GB` estável** | **`-399 MB` pico VRAM + auto-headroom universal** |
| **Erros / TDR / Manchas Pretas (`NaN`)** | Risco em shaders rápidos | `0` | **`0` erros, `0` TDRs, `0` manchas pretas** | **Auditado visualmente frame a frame** |

```text
FPS Médio Nativo (FG=off, DXR ON, GI=high, Refl=high — maior é melhor):
  Baseline inicial (ad46860) : ███████████████████████████████████▋   35.60 FPS
  Fase 1C (16cbd7b)          : ██████████████████████████████████████▍ 38.37 FPS
  BTA6 Atual (51260fd)       : ███████████████████████████████████████▏ 39.13 FPS  (+9.9% nativo)

0.1% Low Nativo (menor queda nas cenas pesadas — maior é melhor):
  Baseline inicial (ad46860) : ██████████████████▋                     18.64 FPS
  Fase 1C (16cbd7b)          : ███████████████████████▌                23.54 FPS
  BTA6 Atual (51260fd)       : ████████████████████████▏               24.18 FPS  (+29.7%)
```

### 2. Arquitetura das Otimizações desta Versão

| Subsistema | O que foi implementado | Benefício Direto |
| :--- | :--- | :--- |
| **Shaders Multi-Vendor (`T-GRAAL-10`)** | `LARP_HOST_FLOAT=63` (default ON em AMD/NVIDIA/Intel): 6 intrínsecas de hardware estritamente **NaN-safe** (`FMax/FMin`, `legacy_mul` com fator constante, `med3`/`Saturate`, `legacyF32ToF16` 1-op, `Sin/Cos`, `FMad` fora de `SV_Position/SV_Depth`) preservando `amd_strict_fp()` contra manchas pretas. | **`+0.76 FPS` nativos estatisticamente significativos**, **`-498 MB` RSS** e **`-648 MB` Commit** com **0 manchas pretas** em sombras profundas. |
| **VRAM Universal Out-of-the-Box** | **`LARP_AUTO_CARD_HEADROOM`** (reserva margem anti-paging DXGI automática quando `--card-budget` é omitido: `15% / 768 MiB` em `<=8.5 GiB`, `512 MiB` em `<=13 GiB`, `256 MiB` em `>13 GiB`) + **`texheap` em 3 faixas (`32 / 64 / 128 MiB`)** + **`LARP_ALLOCATOR_TRIM`** + **`LARP_COPIES_LRU_EVICT`**. | Funciona direto de fábrica em GPUs de 6 a 24+ GB sem flags manuais; reduz pico de VRAM em **`-399 MB`** na RX 6600 (`64 MiB` blocks) evitando quedas para ~8 FPS. |
| **Pausa / Despausa Limpa (`51260fd`)** | Separação do `PAUSE_EPOCH` bump (re-hidratação de BLAS estáticos para vidros/espelhos/sombras) do `d.reset = 1` do FSR 3.1. | Mantém **vidros e reflexos limpos** ao despausar **sem o flash branco de ~1 segundo** causado pelo reset da auto-exposição interna do FSR 3.1. |
| **Qualidade Visual & Guardrails** | Clamp de `upscaler_mode = native` no `series-s` elevado de `0.667` → **`0.77` (Ultra Quality)** + `upscaler_sharpening` padrão ajustado para **`0.1`** + `LARP_AMD_GLASS_PREPASS=1` + `BLAKE3` static BLAS dedup (`LARP_RT_REHYDRATE_DEDUP`). | Texturas `full` e nitidez limpa sem *ringing* ou serrilhado artificial em paredes lisas e veículos. |
| **Streaming & Estabilidade** | `LARP_RANGE_ALLOC_FIX`, `LARP_TEXEVENT_THREADS=4`, `LARP_DSTORAGE_STAGING_MB=128`, `LARP_HEAP_DIRECT`, `LARP_SUBMIT_AHEAD=1`, `SegmentHeap` + `Lazy SEC_RESERVE`. | Zero travamentos em alta velocidade e carregamento fluido de mapa. |

> [!NOTE]
> **Nota Transparente sobre Uso de RAM em Sessões Longas:** manter a VRAM protegida contra paginação WDDM em placas de 8 GB pode elevar o uso de RAM do sistema para ~10–12 GB em sessões de várias horas (com 16–32 GB de RAM). O *trimming* adicional de RAM do lado CPU está mapeado como próxima frente de otimização.

---

### 3. Opções Testadas em Matriz A/B e Rejeitadas Propositalmente

| Flag / Opção Testada | Resultado Medido vs. BTA6 Padrão | Decisão |
| :--- | :--- | :--- |
| `vrs_enabled = on` | `-0.58 FPS` com perda de nitidez periférica | **Desativada** |
| `LARP_RT_FAST_TRACE = all` | `-1.52 FPS` e `+43 MB` no pool RT | **Desativada** |
| `LARP_TEX_BLOCK_MB = 16` ou `32` *(em 8 GB)* | `32 MiB`: `-4.4 FPS`, `3.523` falhas `no_room` e stutter; `16 MiB`: `7×` mais stutter | **Substituído pela faixa `64 MiB`** |
| `LARP_KEEP_SRV_LAYOUT = 1` *(em `768p`)* | `-1.89 FPS` em resoluções que cabem no Infinity Cache | **Opt-in OFF** *(útil em `1440p`/`4K`)* |
| `LARP_WAIT_SPIN_US = 50` / `LARP_JOIN_WAKE = 1` | `-1.58` a `-1.82 FPS` por contenção em CPUs 16t | **Opt-in OFF** *(útil em `24+` threads)* |

---

### 4. Perfis Automáticos de Hardware (`PLAY_BTA6.ps1` — Tier 0 a Tier 4)

| Tier | VRAM Detectada | Perfil | `card-budget` | `stream-budget` | `arena-keep` | `dstorage-workers` | Resolução Padrão |
| :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **Tier 0** | `<= 4.5 GB` | `series-s` | `3200 MB` | `1280 MB` | `16 MB` | até `4` | `1280×720` |
| **Tier 1** | `4.6 – 6.9 GB` | `series-s` | `4600 MB` | `1600 MB` | `24 MB` | até `6` | Nativa (`<=768p`) ou `720p` |
| **Tier 2** | **`7.0 – 9.5 GB` (ex.: RX 6600 8 GB)** | **`series-s`** | **`5400 MB`** | **`2048 MB`** | **`32 MB`** | até `6` | Nativa (`<=900p`) ou `720p` |
| **Tier 3** | `9.6 – 13.5 GB` | `series-s` | `78%` VRAM (`7600–9200 MB`) | `3072 MB` | `64 MB` | até `8` | Nativa (`<=1080p`) ou `1080p` |
| **Tier 4** | `>= 13.6 GB` | `series-x` (`>=28 GB` RAM) | `80%` VRAM (`11500–14000 MB`) | `4096 MB` | `128 MB` | até `8` | Nativa do monitor |

### 5. Variáveis de Ambiente Principais (todas reversíveis sem recompilar)

| Variável | Padrão | Função |
| :--- | :---: | :--- |
| `LARP_HOST_FLOAT` | `63` *(binário)* | Ativa as 6 intrínsecas de shader NaN-safe multi-vendor `T-GRAAL-10` (`0` desliga; incluído no hash do cache). |
| `LARP_AUTO_CARD_HEADROOM` | `1` *(binário)* | Reserva automática de margem DXGI anti-paging quando `--card-budget` não é informado (`0` desliga). |
| `LARP_ALLOCATOR_TRIM` | `1` *(binário)* | Libera `ID3D12CommandAllocator`s ociosos excedentes após picos de draw calls (`0` desliga). |
| `LARP_COPIES_LRU_EVICT` | `1` *(binário)* | Eviction fence-safe de espelhos `Pool::Copies` frios em VRAM sob pressão (`0` desliga). |
| `LARP_FSR_PAUSE_RESET` | `1` *(binário)* | Re-hidrata BLAS estáticos (`PAUSE_EPOCH`) ao despausar preservando a auto-exposição do FSR 3.1 (`0` desliga). |
| `LARP_RT_REHYDRATE_DEDUP` | `1` *(binário)* | Deduplicação determinística `BLAKE3` de BLAS estático re-hidratado (`0` desliga). |
| `LARP_RANGE_ALLOC_FIX` | `1` *(binário)* | Serializa o alocador 16-bit de streaming contra travamentos em alta velocidade (`0` desliga). |
| `LARP_HEAP_DIRECT` / `LARP_SUBMIT_AHEAD` | `1` *(launcher)* | Upload heap direto na GPU (com fallback automático sem ReBAR) e pipelining CPU→GPU. |

### 6. Otimização Avançada (PGO)

Para extrair o último ganho de CPU específico da sua máquina:
1. **Instrumentar:** `$env:RUSTFLAGS = "-C target-cpu=native -C profile-generate=D:\pgo_raw --cfg pgo_gen"; cargo build --release -p larp`
2. **Coletar perfil:** jogue 2–3 minutos em área 3D aberta e feche a janela normalmente pelo `X`.
3. **Mesclar:** `llvm-profdata merge -o bta6.profdata D:\pgo_raw\*.profraw`
4. **Compilar final:** `$env:RUSTFLAGS = "-C target-cpu=native -C profile-use=D:\bta6.profdata"; cargo build --release -p larp`

---

## Licença e Créditos

Licenciado sob **GPL-3.0-or-later** (ver [`LICENSE`](LICENSE), [`NOTICE.md`](NOTICE.md) e [`CHANGELOG.md`](CHANGELOG.md)).

Construído sobre fundações open-source `GPL-3.0-or-later` da comunidade de camadas de compatibilidade D3D12/HLE, workarounds AMD RDNA, gerenciamento de memória/pipelines e bibliotecas *third-party* sob suas respectivas licenças.
