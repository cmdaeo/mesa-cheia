# Mesa Cheia

Gestor de torneios para o teu PC: organiza equipas ou pessoas, gera emparelhamentos e rondas, controla mesas e árbitros, projeta um ecrã grande para a sala e sincroniza tudo em rede local - sem depender de internet nem de contas na nuvem.

Aplicação nativa para Windows feita com **Tauri 2** (Rust + WebView2) e **React 19**, com base de dados **SQLite** local e um servidor **Axum** embutido para telemóveis e TV.

![Gestão do torneio no Mesa Cheia](docs/screenshots/gestao.png)

## Funcionalidades

- **Cinco formatos de jogo:** equipas fixas (`fixed_pairs`), sorteio único (`random_once`), rotação por ronda (`rotating`), eliminatória (`knockout`) e liga (`league`), além de pipelines multi-fase (ex.: grupos → eliminatórias).
- **Emparelhamento configurável:** por nível ou aleatório, prevenção de parceiros/oponentes repetidos com *cooldown* de revanches, potes, ordem de sorteio (shuffle, chegada, potes, cabeças de série) e preferências «jogar com / não jogar com».
- **Resultados flexíveis:** marcador livre, primeiro a X ou total fixo (ex.: 120 pontos na sueca), contagem por equipa ou por pessoa, sets, empates/Soft Draw, faltas de comparência e penalizações.
- **Mesas e árbitros:** mesas com nome e ordem, atribuição manual ou automática, PIN de árbitro de 6 dígitos por mesa e portal no telemóvel para pedir o início ou enviar resultados para aprovação da organização.
- **Ecrã grande:** dashboard para projetar na sala com mesas em jogo, próximas mesas, percurso/classificação, relógio e modo claro/escuro; a barra de controlos oculta-se automaticamente e reaparece ao mover o rato para a base do ecrã.
- **Dados no teu computador:** SQLite local, backups automáticos, exportação CSV/JSON e registo de auditoria das ações.
- **Configuração assistida:** assistente em 4 passos (formato e equipas, pontuação, condição de vitória, nome e confirmação) com sugestões de nome adequadas ao formato e vista completa por secções para quem quer todos os controlos à vista.
- **Simulador de formato:** estima rondas, jogos, mesas por ronda, isenções e duração antes de criar o torneio.

## Modos de utilização

| Modo | Como funciona |
| --- | --- |
| **Offline (só PC)** | A aplicação desktop usa a API Tauri diretamente e guarda tudo em SQLite local. Não precisa de rede. |
| **Rede local (LAN)** | No ecrã **Sessão**, a organização liga o servidor embutido na porta **8080** (`0.0.0.0`). Telemóveis, portáteis e a TV abrem `http://<ip-do-pc>:8080` na mesma rede Wi-Fi/Ethernet. |

Não há servidor na nuvem nem sincronização externa: os clientes da LAN falam diretamente com o teu PC.

### Como sincroniza

1. Qualquer escrita (resultado, mesa, ronda, plantel) é feita na base de dados local e dispara `broadcast_refresh` no servidor embutido.
2. O evento é difundido por WebSocket para os clientes ligados (o mesmo mecanismo serve a organização, o portal do árbitro e a TV).
3. O cliente web reage com reconexão exponencial (1 s até 15 s) e *ping* a cada 5 s; o ecrã grande também atualiza por polling a cada 2 s como rede de segurança.

Endpoints WebSocket: `/api/ws` (clientes), `/api/tournaments/:id/tv/ws` e `/api/tv/:id/ws` (dashboard TV).

## Arquitetura

```
┌──────────────────────────────┐        ┌─────────────────────────────────┐
│  Interface (React 19 + Vite) │        │  Telemóveis / TV na LAN         │
│  Tailwind v4 · TypeScript    │        │  (browser, mesma rede)          │
└──────────────┬───────────────┘        └───────────────┬─────────────────┘
               │ invoke (Tauri)                         │ HTTP + WebSocket
┌──────────────▼────────────────────────────────────────▼─────────────────┐
│  Núcleo Rust (Tauri 2) - comandos, motor de torneios, SQLite (rusqlite) │
│  Servidor embutido Axum 0.7: REST + WS + SPA servida em 0.0.0.0:8080     │
└──────────────────────────────────────────────────────────────────────────┘
```

- **Frontend:** React 19, React Router 7, Vite 8, Tailwind CSS v4, `lucide-react`, `qrcode.react`, `zustand`. A camada `src/lib/api.ts` escolhe automaticamente entre a API Tauri (desktop) e a API HTTP (browser na LAN).
- **Backend:** 69 comandos Tauri, 78 rotas REST e 3 endpoints WebSocket. O motor de torneios (`src-tauri/src/engine`) concentra regras de formatos, emparelhamento, progressão de fases e desempates.
- **Dados:** SQLite embutido via `rusqlite` (feature `bundled`), sem instalação externa.

### Métricas reais (v1.0.0, build de release Windows x64)

Medidas numa máquina local com Windows, a partir do build de release e do instalador gerados pelo projeto:

| Item | Valor |
| --- | --- |
| Instalador NSIS (`Mesa Cheia_1.0.0_x64-setup.exe`) | 3 443 632 B ≈ **3,3 MiB** |
| Executável instalado (`mesa-cheia.exe`) | 9 978 880 B ≈ **9,5 MiB** |
| Frontend compilado (`dist/`) | ≈ **866 KB** (JS 699 KB, CSS 53 KB, 4 fontes `.woff2` 109 KB) |
| Janela disponível no arranque | **0,9 s** no primeiro arranque; **0,05 s** nos seguintes (mediana de 3 execuções; mede a janela nativa, não o fim do carregamento da interface) |
| Memória em repouso | ≈ **131 MiB** de *working set* (processo Rust 24-30 MiB + processos WebView2 ≈ 103 MiB) |
| Base de dados local | 151 552 B ≈ **148 KiB** (`data.sqlite3` com 1 torneio) |

## Dados e backups

- **Localização:** `%APPDATA%\MesaCheia\` (por omissão) - `data.sqlite3`, `auth.json` e pasta de backups.
- **Backups automáticos:** a cada **5 minutos**, em cópias atómicas `data-<timestamp>.sqlite3`, mantendo as últimas **20**.
- **Backup manual:** `VACUUM INTO` a partir da interface/API (`POST /api/backup`).
- **Exportação:** CSV e JSON por torneio; auditoria consultável com limite configurável.

## Segurança

- A palavra-passe de organização é opcional e guardada como *hash* **Argon2** em `auth.json`; as sessões vivem em memória e são limpas quando a palavra-passe muda ou a aplicação reinicia.
- Se não definires palavra-passe, a aplicação fica de acesso aberto - útil em offline, a ter em conta na LAN.
- Limite de tentativas de login: **5 por IP em 300 s**.
- PINs de árbitro temporários, de 6 dígitos, com validade configurável (1 h por omissão).
- O servidor LAN é **HTTP sem TLS**: usa-o apenas em redes locais de confiança.

## Requisitos e desenvolvimento

Para usar: Windows 10/11 com WebView2 (já incluído na maioria dos sistemas). Descarrega o instalador em [Releases](https://github.com/cmdaeo/mesa-cheia/releases/latest).

Para compilar: Node.js 20+, Rust stable e Visual Studio Build Tools com o workload C++ (pré-requisitos do Tauri no Windows).

```bash
npm install          # dependências do frontend
npm run tauri dev    # aplicação desktop em modo de desenvolvimento
npm run build        # verificação TypeScript + build Vite para dist/
npm run tauri build  # instalador NSIS em src-tauri/target/release/bundle/
```

### Release

O workflow `.github/workflows/release.yml` corre em `windows-latest` quando é empurrada uma tag `v*` (ou manualmente via `workflow_dispatch`) e cria um *draft release* do GitHub com o instalador NSIS gerado pelo `tauri-action`.

## Estrutura do repositório

```
.
├── .github/workflows/release.yml   # build Windows + draft release em tags v*
├── docs/                           # landing page estática (GitHub Pages)
│   ├── index.html
│   ├── fonts/                      # Schibsted Grotesk + Azeret Mono (locais)
│   └── screenshots/                # capturas reais da aplicação
├── public/                         # ícone, logótipo e fundos estáticos
├── src/                            # frontend React + TypeScript
│   ├── components/                 # ScoreEditor, FormatSimulator, BracketView, …
│   ├── lib/                        # api, domínio, pontuação, WebSocket, tipos
│   └── routes/                     # Home, Setup, Tournament, Manage, BigScreen, Referee, …
└── src-tauri/                      # backend Tauri/Rust
    └── src/
        ├── commands/               # comandos Tauri (regras, torneios, resultados)
        ├── db/                     # SQLite, migrações e backups automáticos
        ├── engine/                 # motor de formatos, emparelhamento e fases
        ├── server/                 # Axum: REST, WebSocket e SPA embutida
        └── lib.rs                  # arranque, estado e registo de comandos
```

## Capturas

| Ecrã grande | Portal do árbitro |
| --- | --- |
| ![Ecrã grande com mesas em jogo e percurso](docs/screenshots/ecra-gigante.png) | ![Portal do árbitro no telemóvel](docs/screenshots/arbitro-mobile.png) |

![Simulador de formato](docs/screenshots/formato-simulador.png)

### Assistente de configuração

| Passo 1 · Formato & Equipas | Passo 2 · Pontuação |
| --- | --- |
| ![Assistente, passo 1: formato e equipas](docs/screenshots/assistente-1-formato.png) | ![Assistente, passo 2: pontuação](docs/screenshots/assistente-2-pontuacao.png) |

| Passo 3 · Vitória | Passo 4 · Nome & Confirmar |
| --- | --- |
| ![Assistente, passo 3: condição de vitória](docs/screenshots/assistente-3-vitoria.png) | ![Assistente, passo 4: nome e confirmação](docs/screenshots/assistente-4-confirmar.png) |

