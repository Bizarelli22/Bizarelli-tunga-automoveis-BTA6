# BTA6 — High-Efficiency D3D12 / HLE Compatibility Runtime & Biza's Launcher

<p align="center">
  <img src="docs/bta6-cover.jpg" alt="BTA6 — Bizarelli Tunga Automóveis 6" width="420" />
</p>

<p align="center">
  <a href="https://github.com/Bizarelli22/Bizarelli-tunga-automoveis-BTA6/releases/latest">
    <img src="https://img.shields.io/badge/BAIXE%20AQUI%20O%20BIZA'S%20LAUNCHER-Clique%20para%20Download%20(Windows%20x64)-22c55e?style=for-the-badge&logo=windows" alt="Baixe Aqui o Biza's Launcher" />
  </a>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPLv3-blue.svg" alt="GPL v3" /></a>
  <a href="#como-instalar-e-jogar-passo-a-passo-sem-comandos"><img src="https://img.shields.io/badge/Instalacao-100%25%20Visual%20(Sem%20CMD)-eab308.svg" alt="Sem CMD" /></a>
  <a href="#comparativo-técnico-e-gráfico-atualizado"><img src="https://img.shields.io/badge/Graphics-D3D12%20SM%206.6%20%2B%20DXR-E63946.svg" alt="D3D12 DXR" /></a>
  <a href="#comparativo-técnico-e-gráfico-atualizado"><img src="https://img.shields.io/badge/Focus-Universal%206--24%20GB%20VRAM%20%2F%20Native%20FPS-2A9D8F.svg" alt="Universal VRAM" /></a>
</p>

Camada de compatibilidade e tradução **Direct3D 12 / HLE** em Rust (open-source, `GPL-3.0-or-later`) acompanhada pelo **Biza's Launcher** — construída para entregar **FPS nativo real (sem depender de Frame Generation)**, **águas, vidros, cabelos e rostos limpos**, **evicção automática de VRAM para sessões longas de várias horas**, **quarentena 1-clique de versões antigas**, **auto-calibração por GPU/VRAM** e **atualização transparente em 1 clique**.

> [!IMPORTANT]
> **Aviso Legal & Escopo Clean-Room:** Este repositório contém **exclusivamente o código-fonte do runtime D3D12/HLE, o Biza's Launcher e documentação técnica**. **Nenhum executável de terceiros, arquivo proprietário, chave, mídia ou ativo protegido por direitos autorais é incluído, hospedado ou distribuído aqui.** Você deve fornecer sua própria pasta local de arquivos compatíveis legalmente obtidos. Projeto independente, sem afiliação a fabricantes ou publicadoras (ver [`NOTICE.md`](NOTICE.md)).

---

## Como Instalar e Jogar (Passo a Passo — Sem Comandos!)

Você **não precisa abrir CMD nem PowerShell**. Basta seguir estes 5 passos na ordem:

> [!WARNING]
> **NÃO baixe clicando em `Code -> Download ZIP`!** O ZIP de código-fonte do GitHub **não contém** o `BizasLauncher.exe` nem o `bta6.exe` prontos. Baixe sempre o pacote **`bta6-win64.zip`** pelo botão verde abaixo (aba **Releases**).

### Passo 1 — Baixe o Pacote Pronto (`bta6-win64.zip`)
- 👉 **[CLIQUE AQUI PARA BAIXAR O BIZA'S LAUNCHER (`bta6-win64.zip`)](https://github.com/Bizarelli22/Bizarelli-tunga-automoveis-BTA6/releases/latest)**
- **Baixe apenas o arquivo `bta6-win64.zip`** (o arquivo `SHA256SUMS.txt` listado na release é usado automaticamente em segundo plano pelo atualizador do Launcher para conferir integridade — você não precisa baixá-lo manualmente).
- Mantenha o driver da sua placa de vídeo atualizado: **[Driver AMD](https://www.amd.com/pt/support)** · **[Driver NVIDIA](https://www.nvidia.com/pt-br/drivers/)** · **[Driver Intel Arc](https://www.intel.com.br/content/www/br/pt/download-center/home.html)**.

### Passo 2 — Extraia em uma pasta limpa e abra o Launcher
1. Clique com o botão direito em **`bta6-win64.zip`** → **Extrair tudo...** em uma pasta **separada e limpa** (exemplo: `D:\BTA6\`).
   - *Importante:* **NÃO** jogue os arquivos do BTA6 dentro da pasta grande dos seus arquivos locais (~200 GB). O **Biza's Launcher** roda 100% portátil em pasta separada e nunca altera seus arquivos originais.
2. Abra a pasta extraída (`D:\BTA6\`) e dê **dois cliques em `BizasLauncher.exe`**.

### Passo 3 — Indique a pasta dos arquivos e limpe versões antigas (1 clique)
1. Na tela inicial do **Biza's Launcher**, clique em **"Escolher pasta" / "Choose Folder"** e selecione a **pasta raiz** onde ficam os seus arquivos locais (o Launcher encontra automaticamente a subpasta correta — mesmo se você clicar na pasta externa).
2. Se você já usou outro runtime antes, abra a aba **System** na barra lateral: se houver binários antigos, DLLs proxy ou variáveis de ambiente conflitantes, clique em **"Isolar e abrir pasta"** — o Launcher move apenas os conflitos para uma pasta de quarentena segura (`_bta6_quarantine_backup\`) e abre a pasta para você revisar ou apagar quando quiser, sem tocar nos arquivos base nem nos seus saves.
3. Para trazer saves anteriores com backup automático, use a aba **Saves**.

### Passo 4 — Auto-Calibre, Baixe os Runtimes Oficiais e Prepare os Shaders (1ª vez apenas)
1. Na aba **Runtimes**, o Launcher detecta automaticamente sua placa (**AMD**, **NVIDIA** ou **Intel**) e destaca **somente os runtimes necessários para a sua GPU** — clique em **"Instalar Essenciais"** (verificação SHA-256 automática).
2. Volte para **Jogar** e clique no botão **"Auto-Calibrar PC"** no cabeçalho de *Quick settings*: ele aplica automaticamente o perfil mais seguro e rápido para a sua GPU e quantidade de VRAM (bloqueando opções incompatíveis como DLSS em placas AMD/Intel).
3. Clique em **"Preparar shaders"** no rodapé e aguarde alguns minutos na 1ª execução. Depois disso, o cache fica salvo em um único diretório e o jogo abre em segundos (`~40 ms` de preload com cache quente).

### Passo 5 — Jogue e Atualize em 1 Clique!
- Clique no botão **▶ Jogar** no canto inferior direito (funciona inclusive **offline**, sem internet).
- **Atalhos e Qualidade de Vida dentro do jogo (todos editáveis com Tecla Primária + Alternativa no `F10` ou no Launcher):**
  - **`F10`** → menu gráfico + **Controles estilo Dota 2** (presets em 1 clique, teclas Primária/Alternativa, inclusive Analógico Direito `I/J/K/L`, e atualização dos botões na tela ao vivo sem reiniciar).
  - **`F9`** → telemetria limpa de FPS, VRAM e RAM em tempo real.
  - **`F4`** → **BTA6 Lab** (clima, hora do dia, câmera/testes — acompanha automaticamente o idioma do jogo em 10 idiomas, incluindo `pt-BR`).
  - **Veículos & `BTA6 QoL Pack` (configurável ao vivo na aba `Mods` do Launcher):** **`E` / `Ctrl`** buzina, **`H`** faróis, **`T`** teto solar/conversível, **`Z`** menu do veículo, **`X`** abaixar no carro, **`G`** travar/destravar portas, **`N`** vidros elétricos, **`K`** cruise control, **`B`** piloto automático manual (ou automático ao pegar o celular com GPS marcado), **`F`** toque curto mantém motor ligado ao sair / segurar desliga, **`,` `.` `/`** setas e pisca-alerta.
  - **`Alt + Enter`** → alterna tela cheia / janela.
- **Para atualizar no futuro:** clique em **"Check updates"** no canto inferior esquerdo do **Biza's Launcher** — ele compara `SHA-256` separadamente para o **Launcher** e para a **Engine (`bta6.exe`)**, permitindo atualizar cada um sem perder saves nem cache.

---

### Configuração Gráfica Recomendada (Botão `Auto-Calibrar PC` ou Menu `F10`)

| Opção | Recomendado (8 GB+ / Nativo) | Por quê |
| :--- | :---: | :--- |
| **Perfil de Console** | `Series S` (`≤ 10 GB` VRAM) · `Series X` (`≥ 12 GB`) | Evita estouro de VRAM em placas de 8 GB |
| **Upscaler** | `FSR` (AMD) · `DLSS` (NVIDIA) · `XeSS` (Intel) | Reconstrução nativa da sua GPU (opções incompatíveis bloqueadas) |
| **Modo do Upscaler** | `Ultra Quality` (`0.77`, AMD) · `Quality` (RTX/Arc) | Máxima nitidez sem pesar como 4K nativo |
| **Nitidez (`Sharpening`)** | `0.1` | Nitidez limpa em rostos e cabelos sem shimmer artificial |
| **Frame Generation** | `Off` *(opcional `2x` se desejar)* | Prioriza fluidez real nativa sem latência ou artefatos |
| **Limite de FPS** | `60` | Precisão de `±0,1 ms` via Windows High-Res Waitable Timer |
| **Texturas / Sombras / RT** | `Default` + `SSRO = 4` | Melhor equilíbrio nativo com água, cabelos e rostos limpos |

<details>
<summary><strong>Modo Avançado (Desenvolvedores): Compilar pelo código-fonte manualmente</strong></summary>

Requer [Git](https://git-scm.com/download/win), [Rust](https://rustup.rs/) `1.88+`, [Visual Studio Build Tools C++](https://visualstudio.microsoft.com/visual-cpp-build-tools/) e Node.js `22+`:

```powershell
git clone https://github.com/Bizarelli22/Bizarelli-tunga-automoveis-BTA6.git
cd Bizarelli-tunga-automoveis-BTA6

# 1. Compilar o runtime BTA6 otimizado para a sua CPU
$env:RUSTFLAGS = "-C target-cpu=native"
cargo build --release -p larp

# 2. Compilar o Biza's Launcher
cd launcher
npm install
npm run build
cd src-tauri
cargo build --release
```

Ou utilize o script portátil [`PLAY_BTA6.ps1`](PLAY_BTA6.ps1):
```powershell
powershell -ExecutionPolicy Bypass -File .\PLAY_BTA6.ps1 -Target "D:\Caminho\Para\Sua\PastaRaiz"
```
</details>

---

## Apoie o Projeto

O **BTA6** e o **Biza's Launcher** são mantidos de forma independente, gratuita e open-source. Se o projeto melhorou a fluidez e a qualidade gráfica no seu PC e você quiser apoiar novas otimizações (de forma totalmente voluntária):

- **LivePix:** https://livepix.gg/bizarelli
- **Chave Pix (aleatória):** `58b8280d-4fef-415c-a23b-ecebdd71267a`

<p>
  <img src="docs/pix-qr.png" alt="QR Code Pix BTA6" width="200" />
</p>

---

## Comparativo Técnico e Gráfico Atualizado

### Bancada de Medição (Hardware Piso — 8 GB VRAM)
- **CPU:** AMD Ryzen 7 5700X (8c/16t Zen 3)
- **GPU:** AMD Radeon RX 6600 **8 GB** (RDNA 2, SAM/ReBAR ON)
- **RAM:** 32 GB DDR4-3600 · **OS:** Windows 11 Pro x64
- **Carga de teste:** Perfil `series-s` · `1366×768` (1:1 nativo) · **DXR / Ray Tracing ON (`SSRO=4`)** · **FSR 3.1 `ultra quality`, `sharpening=0.1`** · **`FG=off` (100% FPS nativo)** · cache quente em estresse dinâmico 3D contínuo (`182 s`, incluindo movimentação, combate, pausa/despausa dentro da água e navegação em baía aberta).

### 1. Evolução de Desempenho Nativo (`FG=off`) & Estabilidade

| Métrica (Estresse Multi-Bioma & Cidade, DXR ON, `FG=off`) | Baseline Inicial (`ad46860`) | Release `v2.4.0` (Wave 8) | **BTA6 `v2.5.0` (Waves 9–14 + PGO + QoL Pack)** | Ganho Verificado |
| :--- | :---: | :---: | :---: | :---: |
| **FPS Médio Nativo (`FG=off`, dia / noite tempestade / baía)** | `35.60 FPS` | `40.11` *(dia)* · `45.73` *(noite)* · `39.55` *(baía)* | **`45.93 FPS`** *(dia)* · **`57.23 FPS`** *(noite)* · **`51.75 FPS`** *(baía)* | **`+10,3` a `+16,1 FPS` nativos vs baseline (`+5,8` a `+12,2` vs v2.4)** |
| **FPS Médio & 1% Low em Chuva Densa (`c6_vicecity_rain_dense`)** | `~28 FPS` | `36.67 FPS` *(1% `28.26`)* | **`43.58 FPS`** *(1% **`35.43–36.33 FPS`**)* | **`+6,91 FPS` médios e `+8,07 FPS` no 1% Low com chuva nativa nítida** |
| **Folhagem Pesada (`c3_grassrivers_foliage`)** | `26.10 FPS` | `29.41 FPS` *(1% `26.25`)* | **`36.30 FPS`** *(1% **`32.34 FPS`**, VRAM `-207 MB`)* | **`+6,89 FPS` médios e `+6,09 FPS` no 1% Low** |
| **Latência de Preparo CPU (`prep_ms_avg` / `prep_ms_max`)** | `>10 ms` | `6.17 ms` / `13.5 ms` | **`5.47–5.81 ms`** / **`9.8 ms`** (`-27,4%` pico) | **Submit zero-alloc (`SUBMIT_BATCH` + `FastMap` + `4 KiB` write-in-place)** |
| **VRAM em Uso (`PeakVRAM` na RX 6600 8 GB)** | `6.265+ MB` *(estouro)* | `5.641 – 6.546 MB` | **`5.652 – 6.205 MB`** (`99,97% Hardware: Independent Flip`) | **Folga permanente em 8 GB VRAM + zero travamento em sessões longas** |
| **Estabilidade em CPUs 6-Core / `<= 8` Threads** | `154` hitches | `154` hitches *(pacer ON)* | **`71` hitches (`-54%`)**, recorde `1% Low` / `0,1% Low` | **Guardrail automático no `Auto-Calibrar PC` (`frame_pacing=off` em `<= 8` threads)** |
| **Fidelidade Visual (`NVIDIA FLIP`, `Errors`, `DevRemoved`)** | Rastro na água, flash/mancha | `FLIP = 0.0162`, `Errors=0` | **Máscaras FSR nativas do motor (`reactive` + `transparency`), `Errors=0`, `DevRemoved=0`** | **Chuva, água, cabelos, rostos e prompts PC ao vivo 100% fiéis** |

### 2. Arquitetura das Otimizações Implementadas

| Subsistema | O que foi implementado | Benefício Direto |
| :--- | :--- | :--- |
| **Máscaras Nativas FidelityFX, `4 KiB` Write-in-Place, Submit Zero-Alloc & PGO 6-Biomas (Waves 9–12)** | Ativa as máscaras nativas `reactive` + `transparency_and_composition` do executável (com compensação de `pre_exposure` exclusiva do FSR e `-0,08 ms` GPU), reduz `heapfeed/direct.rs` para `4 KiB` (`70–98,2%` write-in-place), converte `SUBMIT_BATCH` (`host.rs`) e `COMPUTE_SCRATCH` (`barriers.rs`) para buffers `thread_local!` zero-alloc com `FastMap` (`SplitMix64`) + cache MRU, e aplica perfil **PGO 6-Biomas + Fat LTO + `x86-64-v3`**. | Recorde absoluto de FPS nativo em **todos os biomas** (`45.93` dia, `57.23` noite/tempestade, `51.75` baía, `43.58` chuva densa, `36.30` folhagem), `prep_ms_max -27,4%` (`9.8 ms`) e `99,97% Hardware: Independent Flip`. |
| **Controles PC Estilo Dota 2, Prompts Dinâmicos ao Vivo & `BTA6 QoL Pack` (Waves 13–14.2)** | Slots **Primária + Alternativa** em todas as ações (inclusive Analógico Direito **`I/J/K/L`**) com redesenho ao vivo dos ícones de tecla na tela (`Shift / ↵`, `J / Q`) sem reiniciar, presets 1-clique no `F10`, Toast HUD discreto, correção da buzina (`E`/`Ctrl` em carros), ações de veículo na mão esquerda (`H`/`T`/`Z`/`X`), `WASD` como setinhas restrito ao Pause/Menus/`F10`/Celular via bridge nativo, e mod nativo **`BTA6_QoL.asi`** (Piloto Automático no celular com GPS, Cruise Control, Portas `G`, Vidros `N`, Motor Ligado `F` Tap/Hold, Setas) com hot-reload na aba `Mods` do Launcher. | Conforto nativo de PC para dirigir, navegar menus/celular e jogar minigames sem conflitos de tecla e com configuração instantânea ao vivo. |
| :--- | :--- | :--- |
| **Promoção de Bindings na Root Signature (`LARP_PROMOTE_BINDINGS=1`) + Top-4 Compute `cs_6_6` + `ViewShadow` + `FlatBundleCache` + `Pool::Bind` Cap (Wave 8A–8E)** | Promove CBVs, SRVs, tabelas de descritores e bundles direto na Root Signature D3D12 (`VSH2`), adiciona espelho CPU-only `ViewShadow` (spec D3D12 para `CopyDescriptors`), adaptação `2D → 2DArray` (`array_view`), `FlatBundleCache` zero-alloc em stack, `StagedMemo` 2-way, `CachedCbv` com revalidação cross-epoch, `PLACED_SHARDS` 64-way, Top-4 compute shaders (`2dc364df`, `34fb51b8`, `940c2635`, `f0c91b4d`) e `SPARE_MOST_TIGHT = 32 MiB` + `trim_idle_bind_spares()` em `host.rs`. | **1ª quebra de `40+ FPS` nativos em Downtown Dia (`40.11 FPS`, `415 peds`)**, novo recorde na baía (`39.55 FPS`, `1% 34.18`), **`Pool::Bind` reduzido para `130–159 MB`** (`-16` a `-30 MB` abaixo da v2.3) e `0` erros/regressões visuais. |
| **SM 6.2 FP16 Nativo (`LARP_NATIVE_F16=2`), 4096 Stripes & AVX2 Shadow Diff (Waves 6A–6B)** | Tradução direta de instruções 16-bit para operações nativas SM 6.2 `half` (auto-ativado em GPUs com `Native16BitShaderOpsSupported`), 4096 stripes de descritores com `WaitOnAddress`, diff AVX2 de shadow heap, full-TLAS Radeon e guarda de jitter TAA. | **`+7%` a `+14%` FPS nativo real** (`+2.2` a `+4.8 FPS`, `FG=off`), menor uso de registradores na GPU e fidelidade idêntica (`FLIP = 0.0155`). |
| **D3D12 Tight Alignment Tier 1 (`LARP_POOL_TIGHT`), WDDM Idle Residency & 3× BLAS Compaction (Waves 6C-1–6C-2A)** | Empacotamento de texturas placed em fronteiras de `4 KiB` via D3D12 Agility SDK `1.620+`, blocos compactos `32 MiB` (`< 10 GiB`), rebaixamento automático de residência WDDM em texturas frias (`resource/idle.rs`) e compactação adaptativa `3×` de BLAS estáticas sob pressão. | **`757–1.182 MB`** de padding de alinhamento economizados no streaming, **`1.637 MB`** salvos em `7.424` BLAS estáticas, `-252 MB` VRAM na baía e `-550 MB` Peak RSS. |
| **Streaming & Hot Paths Lock-Free + `IndirectPin` (Waves 6D-1–7B)** | Diferimento por endereço em `texevents.rs` (`#2796`), priorização de caudas realtime no DirectStorage (`#3791`), `IndirectPin` zero-refcount em `execute_indirect`, reembolso de cota (`#4678`), `SplitMix64`, prefetch L1 em `draw::stand`, fast-path atômico em `object.rs` (`#4696`), `texevents::left` no-op em release (`#3592`) e `rr.rs` zero-alloc. | Recorde histórico simultâneo em **todos os 7 checkpoints** (`45.91 FPS` noite/tempestade, `39.24 FPS` baía, `34.86 FPS` pós-stress com `412 peds` e `1% low 31.03 FPS`). |
| **Empacotamento AMD `copyheaps` (`LARP_PACK_COPIES=1`) + `memory_saver` + `pager` UI Guard (Wave 5A)** | Empacota 4 buffers pequenos (`<= 192 KiB`) em heaps compartilhados de `256 KiB` em GPUs AMD `< 17 GiB` (eliminando o desperdício de `4×` do padding do driver AMD), amplia `ALIAS_SHARE_UNDER` até `16 GB`, protege categorias de mapa/UI (`<= 64 MiB`), decodifica BCPack em faixas na stack (`8 MiB → 8 KiB/thread`) e solta sombras ociosas em RAM mais cedo em PCs `<= 24 GiB`. | Corta `~200 MB` de VRAM "invisível" (`named by no pool`) e `~86 MB` de `Copies` na RX 6600, sem jamais travar carregamento de mapa ou UI. |
| **Slabs RT `2 MiB`, Segregação Total de BLAS & Pool `Bind` de `32 MiB` (Wave 5B)** | Reduz slabs compartilhados de Ray Tracing para `2 MiB` em GPUs `< 10 GiB` (2 slabs por heap `CardTilesFixed` de `4 MiB`), seleciona o slab mais cheio (*busiest-first*), direciona cópias compactadas do próprio título para `COMPACTED_SLABS` (`LARP_RT_COMPACT_SEGREGATE=1`), e substitui buffers fixos de `1 MiB` por lista de comando por um pool compartilhado de `32 MiB` (`256 KiB` inicial). | **`414 MB`** economizados em `2.304` BLAS estáticos, `RayTracing` reduzido para **`287 MB`**, `card_mb` estabilizado em **`5.837 MB`** (**`702 MB` de folga livre** em 8 GB VRAM) com **`42,45 FPS`** médios nativos (`FG=off`). |
| **Evicção de Texturas em Sessões Longas (`LARP_PLACED_UNMAP_EVICT=1`)** | Quando o pager desmapeia memória de bairros/objetos antigos, o motor desanexa o intervalo GPU em lote, invalida views staged e aposenta as cópias D3D12 atrás das submissões em voo (`placed_evicted_held=0`), aliado a `LARP_RESIDENCY_PRIORITY=1` (`HIGH`), `LARP_VRAM_DRAIN_RECOVER=1` e `texheap` em 3 faixas (`32/64/128 MiB`). | Mantém a VRAM em platô estável por horas seguidas (`-453 MB` Peak RSS, `-47%` pior frame) e impede a queda progressiva para `~8 FPS` e flashes de texturas reutilizadas. |
| **Água, Reflexos & Zero Mancha Pós-Pause** | **1)** `rt.rs` rearma `LARP_RT_HOLD_FRAMES` apenas após telas de loading reais (`≥ 256` BLAS builds), nunca em pause/mapa/celular (eliminando a mancha de `~1 s` na água ao despausar); **2)** `AliasPolicy` (`LARP_ALIAS_OWN=26`) isola `R11G11B10_FLOAT` da água por `+12 MB`; **3)** barreiras WAR/RAW em cópias de format-alias (`texture.rs`) evitam texels obsoletos no cache TCC/L2 da AMD; **4)** resolve de água em resolução total (`draw/water.rs`) + máscara auto-reativa FSR (`reactive.rs`). | Água cristalina, refração subaquática limpa e reflexos RT estáveis desde o primeiro frame ao sair do pause — sem borrões, manchas azul-ciano ou rastros ao mover a câmera. |
| **Cabelos, Rostos, Chuva & Estradas** | **1)** `LARP_TEXTURE_BIAS=auto` suaviza o bias secundário (`-1.371 → -0.791`) para rostos e micro-texturas nítidos sem moiré; **2)** `hair_tile_shadows` ativa sombras solares em cabelo em qualquer qualidade de sombra local; **3)** `hairtables.rs` copia LUTs de cor de cabelo no momento de gravação (zero flicker cinza); **4)** amortecedor de alta frequência em `reactive.rs` preserva TAA em fios finos de cabelo/barba; **5)** Rain Fix, gradientes explícitos de normais em asfalto molhado (`sampleGrad`), proteção de 12 pixel shaders de bake e derivadas `ddx/ddy`. | Fidelidade visual de port nativo para PC em personagens, chuva, estradas noturnas e janelas distantes, com `0` erros e `92/92` shaders de precisão ativos. |
| **Precisão de Frame Pacing (`LARP_FRAME_WAITABLE_TIMER=1`)** | Timer de alta resolução por thread (`CreateWaitableTimerExW(CREATE_WAITABLE_TIMER_HIGH_RESOLUTION)`, margem de spin `600 µs`) ativo por padrão + pacer adaptativo de blocking-flip (`LARP_FRAME_PACING=1`, opt-in para não cobrar `-2,5 FPS` em cenários GPU-bound). | Cap de `60 FPS` com precisão de **`±0,1 ms`** (`16.5–16.9 ms`), elevando `WorldFPS min` para `32,3 FPS` sem perda de desempenho nativo. |
| **Proteção de Mips de Personagens (`LARP_MIP_CAP_MODE=peds`, opt-in)** | Hook em `tex_stream_budget_fit` que trava texturas `.ttpf` de personagens/rostos/roupas em mip 0 com histerese de streaming no mundo sob pressão de 8 GB VRAM. | Disponível via variável de ambiente para quem deseja nitidez absoluta em personagens mesmo sob pressão máxima de VRAM. |
| **Biza's Launcher v2.5 (*São Gonçalo Neon* — À Prova de Usuário)** | Identidade visual própria (*São Gonçalo Neon*: obsidiana + esmeralda + ciano + dourado), **detecção automática do idioma do Windows (`Auto`)**, auto-resolução de pasta raiz (`resolve_game_dir`), quarentena não-destrutiva (**"Isolar e abrir pasta"** em `System`), configuração ao vivo do **`BTA6 QoL Pack`** na aba `Mods`, remapeamento Primária + Alternativa com preview ao vivo (`Tela: ...`) inclusive para `I/J/K/L`, guardrails por GPU/CPU (`Auto-Calibrar PC` com guardrail 6-core), modo offline-first e atualizador SHA-256 sem loop para Launcher e Engine. | Qualquer pessoa instala no seu idioma, isola conflitos antigos com total transparência, personaliza controles/QoL ao vivo, calibra e joga sem comandos. |

### 3. Variáveis de Ambiente Principais (todas reversíveis sem recompilar)

| Variável | Padrão | Função |
| :--- | :---: | :--- |
| `LARP_PROMOTE_BINDINGS` | `1` *(binário)* | Promove CBVs, SRVs, descritores e bundles diretamente para a Root Signature D3D12 (`VSH2`, `0` desliga). |
| `LARP_NATIVE_F16` | `auto` *(`2` em SM 6.2+)* | Ativa matemática nativa 16-bit (`half` ALU) em shaders compatíveis (`0` desliga, `1` conservador, `2` completo). |
| `LARP_POOL_TIGHT` | `auto` *(ON Tier 1+)* | Alinhamento `4 KiB` D3D12 Tight Alignment para texturas placed (`757–1.182 MB` de padding salvos; `0` desliga). |
| `LARP_RESIDENCY_IDLE_LOW` | `auto` *(ON `<10 GB`)* | Rebaixa prioridade WDDM de texturas committed frias sob pressão de VRAM (`0` desliga). |
| `LARP_STAND_PREFETCH` | `1` *(binário)* | Prefetch L1 de 2 entradas à frente no loop quente `draw::stand` (`0` desliga). |
| `LARP_PACK_COPIES` | `auto` *(ON em AMD `<17 GB`)* | Empacota 4 buffers pequenos (`<= 192 KiB`) em heaps de `256 KiB` eliminando padding 4× AMD (`0` desliga). |
| `LARP_RT_SLAB_MB` / `LARP_RT_COMPACT_SEGREGATE` | `2` (`<10 GB`) / `1` | Slabs RT de `2 MiB` em GPUs 8 GB + segregação de BLAS compactados em `COMPACTED_SLABS` (*busiest-first*). |
| `LARP_MEMORY_SAVER` | `auto` *(ON `<=24 GB` RAM)* | Solta cópias ociosas em RAM após `5s/3s` em vez de `10s/5s` (`1` força ON, `0` desliga). |
| `LARP_PLACED_UNMAP_EVICT` | `1` *(binário)* | Evicta texturas D3D12 colocadas quando o pager desmapeia a memória (`0` desliga). |
| `LARP_ALIAS_OWN` | `26` *(auto)* | Isola formato `26` (`R11G11B10_FLOAT`, cor amostrada pela água) no alias pool cobrando só seus bytes (`""` desliga). |
| `LARP_ALIAS_TILED_SAFE` | `1` *(binário)* | Isolamento cirúrgico de sobreposições parciais em RT/UAV HDR/RG/RGB10A2 no `AliasPool` (`0` legado, `2` estrito). |
| `LARP_FSR_AUTO_REACTIVE` | `1` *(binário)* | Gera máscara reativa temporal para FSR 3.1/4.x com amortecedor de alta frequência para cabelos (`0` desliga). |
| `LARP_FRAME_WAITABLE_TIMER` | `1` *(binário)* | Windows High-Resolution Waitable Timer por thread (`±0,1 ms` no cap de FPS, `0` desliga). |
| `LARP_FRAME_PACING` | `0` *(opt-in)* | Pacer adaptativo de blocking-flip (`1` ativa `-68%` delta frame-a-frame em troca de `~2 FPS` em carga GPU-bound). |
| `LARP_TEXTURE_BIAS` | `auto` | Atenua secondary LOD bias negativo (`-1.371 → -0.791`) para rostos/cabelos nítidos sem moiré (`off` / `full`). |
| `LARP_MIP_CAP_MODE` | `off` *(opt-in)* | `peds` trava rostos/roupas de personagens em mip 0 sob pressão de 8 GB VRAM com histerese no mundo. |
| `LARP_RESIDENCY_PRIORITY` / `LARP_VRAM_DRAIN_RECOVER` | `1` *(binário)* | Prioridade `HIGH` em superfícies quentes + monitoramento dual DXGI com drenagem sob pressão WDDM. |
| `LARP_LAZY_PIPELINES` | `1` *(binário)* | Startup seletivo rápido (`40–280 ms` quente) compilando o restante assincronamente sob demanda. |

---

## Licença, Agradecimentos e Inspirações

Licenciado sob **GPL-3.0-or-later** (ver [`LICENSE`](LICENSE), [`NOTICE.md`](NOTICE.md) e [`CHANGELOG.md`](CHANGELOG.md)).

O **BTA6 (Bizarelli Tunga Automóveis 6)** é fruto de estudo contínuo em engenharia de compiladores, gráficos D3D12/DXR e otimização nativa para PC. Nosso agradecimento e menção honrosa aos projetos, comunidades e criadores que serviram de fundação técnica, estudo ou inspiração:

- **LARP** — criado e mantido pela comunidade **larpcity** (fundações arquiteturais da camada de tradução D3D12/HLE sob `GPL-3.0-or-later`).
- **Vodka** — criado e mantido por **skuza-oss** e contribuidores (pipeline gráfico, shaders de precisão, otimizações de CPU/VRAM e arquitetura de launcher).
- **vodka-rdna** — criado por **VGLALALA** (workarounds e ajustes específicos para arquiteturas AMD RDNA).
- **PengVIn** — criado pela equipe e comunidade **PengVIn** (pesquisa de desempenho D3D12, VKD3D-Proton e otimizações multiplataforma).
- **Kerosene** — criado por **ACDevkit** (base estrutural open-source sob licença MIT que inspirou o módulo integrado BTA6 Lab).
- **ViceHook** — criado por **0x000NULL** (arquitetura MIT de hooks `.asi` e camada de overlay Direct2D/DirectWrite).
- **FitGirl** — criado por **FitGirl** (referência da comunidade em compressão e empacotamento compacto de arquivos).
- **Boxon** — criado por **CaullenOmdahl** (troca técnica, auditoria arquitetural de gargalos em D3D12.X / RDNA2 e sugestão de rastreamento estruturado por Issues).
- **Outros projetos e criadores da comunidade** — **ApexVI** (**KevinPratap**), **MiniVI** (**Androtim**), **port-gellhorn** (**luannzin**) e todo o ecossistema gráfico e de sistemas open-source (**Rust**, **Tauri**, **SDL3**, **DirectX 12 Agility SDK**, **AMD FidelityFX FSR 3.1**, **Intel XeSS**, **NVIDIA Streamline/DLSS**, **SafetyHook** e **Zydis**).
