# RDNA2: telemetria i pierwszy zestaw zmian wydajnościowych

## Zakres i status

Cel: RX 6800 XT / gfx1030, FPS bazowy i pacing, bez ponownego otwierania
problemów synchronizacji dla domniemanej oszczędności flushów. Brak pomiaru
zysku FPS na sprzęcie w tym środowisku. Zmiany są zatwierdzone i wypchnięte
w [PR #8](https://github.com/NootNoot1234/ReVictory-RDNA2/pull/8); Windows CI
waliduje ten zestaw niezależnie od wcześniejszego zielonego PR #7.

Wcześniejsze zmiany checkoutu są już na `main` przez PR #7; nie zostały
usunięte. PR #8 jest oparty na aktualnym `main`. Dołączony
`rdna2-performance.patch` przedstawia sam zestaw performance względem stanu
wejściowego tej pracy; poprawki są już zastosowane. Dodatkowo PR dopuszcza
tekstowy format `.patch` w istniejących kontrolach rozmiaru/zawartości
repozytorium i zachowuje poprawne puste linie kontekstu unified diff.

## 1. Mapa kodu

| Obszar | Rzeczywiste pliki i symbole |
|---|---|
| Identyfikacja architektury, klucz cache, progi fali | `crates/victory-shader/src/emit/architecture.rs`: `GpuArchitecture`, `relax_wave32`, nowe `relax_program`, `wave_policy_key`, `policy_key` |
| Semantyka guest Wave64, LDS, maski i rozmiar host wave | `emit/lower/mod.rs::Lower::new`, `reads_mask_as_data`, `lane_constant_masks`, `host_max_wave`; `emit/mod.rs::wave32_relax` |
| Sprzątanie DXIL przed serializacją/cache/PSO | `emit/shader.rs::Shader::finish` oraz `crates/victory-dxil/src/bitcode/opt.rs::Module::optimise` |
| Pula i kolejki PSO | `crates/victory-gpu/src/pipeline/make.rs`: `workers`, `spawn_worker`, `worker_count`, `configured_workers`, `slow_limit`, `Queue`, `Pending::make`, `wait` |
| Wywołania sterownika i pipeline library | `pipeline/host.rs::HostPipeline::new`, `pipeline/library.rs` (ścieżki load/create, `MADE`, `LOADED`) |
| Topologia CPU | `cores.rs::cpu_sets`, nowe `physical_cores` / `physical_of` |
| Bariery legacy / enhanced | `list.rs::{barrier, host_barrier, ensure_state}`, `list/groups.rs::{plan, needs, valid}`, `host/rec.rs::Rec::{barriers, global, flush}` |
| Śledzenie stanów tekstur | `host.rs::HostList::{transition, transition_held, settle}` |
| Tworzenie host resources | `resource.rs::{host_texture, host_texture_as, pc_texture_flags}`; `host.rs::{uav_buffer_for, shared_buffer_for}` |
| Deskryptory i port | `descriptor/host.rs::HostHeap::make_listed`, `descriptor/host/templates.rs::PendingCopies::{push, flush}`, `port_descriptors.rs::{take, plan_parts}` |
| FSR upscaling | `crates/victory-hle/src/modules/fidelityfx.rs::record_dispatch_before` |
| FSR Frame Generation | `crates/victory-gpu/src/framegen.rs::{prepare, generate}` |

Ścieżki `emit/...` w tabeli są względne do `crates/victory-shader/src/`.

## 2. Profiler: VICTORY_PERF_STATS

Uruchomienie w PowerShell, przed startem procesu:

```powershell
$env:VICTORY_PERF_STATS = '1'
$env:VICTORY_PERF_INTERVAL = '5' # sekundy, zakres 1..60, domyślnie 5
# Uruchom grę jak dotąd, bez zmiany optymalizatora/upscalera/limitera.
```

Nowe moduły: `victory-gpu/src/perf.rs` oraz `host/perf.rs`.
Działają także bez feature `diagnostics`.

### CPU, PSO i pacing

Wątki robocze dodają liczniki atomowe, a osobny wątek `BELOW_NORMAL`
formatuje/loguje wynik. Wyłączenie flagi nie wykonuje odczytów zegara CPU
ani tworzenia query heaps. Pierwsze włączenie/utworzenie zasobów ma koszt
inicjalizacji; to nie jest obietnica, że alokacja/wywołanie sterownika nigdy
nie zatrzyma CPU.

Log `PERF` (target `victory::perf`, INFO; nie wymaga włączania całego
`VICTORY_STATS_LOG`) obejmuje:

- `translate_inclusive`: czas wykonywania chunków translacji w ścieżce thin;
- `bind_nested`: `draw::State::bind`, zagnieżdżony w translacji;
- `submit_inclusive`: `Host::submit`, łącznie z istniejącymi oczekiwaniami;
- `fsr_record`: CPU w wywołaniu PC FidelityFX upscalera;
- `fg_record`: CPU w prepare oraz callbacku generacji FFX;
- `pso_wait_nested`: czas ścieżki oczekiwania na PSO na pierwszym użyciu;
- `pso_driver_call`: elapsed samego wywołania Create*PipelineState (nie
  trafienia pipeline library i nie czas shaderów pochodzących z cache);
- próby utworzenia PSO w sterowniku, trafienia pipeline library, outstanding
  i best-effort liczba aktywnych buildów / oczekujących zadań. Snapshot nie
  czeka na lock kolejki/guarda; active jest `None`, gdy guard jest wyłączony
  lub jego lock jest zajęty. Active obejmuje build, nie wyłącznie amdxc64;
- liczbę wywołań i slotów **tej konkretnej zbiorczej ścieżki deskryptorów**;
- bazowy FPS z zaakceptowanych presentów, histogram odstępów i górne granice
  p95/p99: 8/12/17/25/34/50/100 ms oraz ogon >100 ms.

To czasy elapsed na workerach (w tym preempcja), a nie próbki CPU-on-core.
**Nie należy sumować kolumn jako rozłącznego budżetu jednej klatki**:
translacja zawiera bind/wait, submit może na nie czekać, a workery pracują
równolegle. Przy braku presentów podane wartości czasu są sumami interwału,
nie ms/frame. P95/p99 to granice histogramu, nie dokładne percentyle;
`None` oznacza brak próbek albo percentyl w ogonie >100 ms. Pacing jest
odstępem zaakceptowanych bazowych presentów na wątku prezentującym, nie
pomiarem scanoutu, input latency ani odstępów dodatkowych klatek FFX.
Pierwszy interwał liczników PSO obejmuje ich dotychczasową historię procesu.

### GPU

Osobna para timestampów obejmuje całą zwykłą host listę — również jej
clamp/helper/copy passes — od otwarcia/resetu do zamknięcia. Raport:
`gpu_host_list_envelope_ms_per_base_frame` i liczba ukończonych list.
To nie jest pełny GPU frame time: preludes, osobne kolejki i praca providera
FG poza `HostList` nie wchodzą do tego zakresu. Nie należy dodawać do niego
czasów passów, które są już wewnątrz tego zakresu.

Dodatkowo timestampy wokół bezpośrednich draw/dispatch, `ExecuteIndirect`,
PC FSR upscalingu oraz FG prepare. Budżet passów jednej listy: 128 par,
plus niezależna para całej listy, z rezerwą passów
48 draw / 48 compute / 16 upscale / 16 FG prepare, żeby wcześniejsze draw
nie zabrały wszystkich slotów upscalerowi. Bez dodatkowych submitów i bez
`WaitForSingleObject`/oczekiwania na nowy fence. `ResolveQueryData` idzie
na zamknięciu listy; CPU czyta dopiero z `HostList::reset_for_pool`, po
zakończeniu istniejącego fence'a. Inne resety odrzucają próbki bez odczytu.
Nie są czytane niedokończone ani nierozwiązane query. Konflikt try-locka,
brak query resources i wyczerpany budżet odrzucają pomiar, nie pracę GPU.

Wyniki są **opóźnione**, a pomiary passów **ograniczone próbkowaniem**:
log zawiera liczbę próbek i dropy. Passy nie obejmują wszystkich wewnętrznych
helper/copy operacji (obejmuje je otaczający zakres host listy); listy
nieoddane do puli nie mają odczytanych wyników. Timestampy mierzą odstęp
zakończenia poprzedniej pracy do zakończenia danego zakresu, nie izolowany
czas ALU przy dowolnym nakładaniu pracy. Dodatkowo same markery mogą zmienić
batching/barrier flush; trzeba porównać profiler on/off.

**Niepełny element zadania:** właściwa generacja klatki FFX nagrywa na
liście należącej do providera, poza lifetime/fence trackerem `HostList`.
CPU callbacku i GPU prepare są mierzone, ale **GPU-time właściwej generacji
nie jest raportowany jako zmierzony**. Bez znanego fence'a kolejki providera
nie dodajemy racy odczytu readbacku ani blokującego waita. Do pełnego pomiaru
potrzebny jest udokumentowany hook ukończenia kolejki FFX albo zewnętrzny
PIX/RGP/GPUView capture z poprawną obsługą dodatkowych kolejek.

## 3. Polityka fal i cache

Dla natywnego guest Wave64 na host RDNA2 z włączonym
`VICTORY_WAVE32_RELAX=1`:

- preferencja Wave32 tylko przy **<64 gościnnych VGPR**, <=32 blokach CFG,
  braku LDS i braku wykrytej semantyki między połówkami fali;
- >=64 VGPR, większy CFG, LDS, `v_mbcnt`, lane read/write, permute, maski
  używane jako dane i istniejące warunki wide zachowują natywne Wave64;
- nie podnosimy natywnego guest Wave32 do Wave64: połączenie niezależnych
  fal może zmienić ballot/redukcje/maski;
- pixel shader nie dostaje wymuszonego `WaveSize(64)`. Istniejące obniżanie
  masek pixel używa fali hosta; preferencja Wave32 pozostaje decyzją
  sterownika. Nie dopisujemy compute-only atrybutu DXIL do pixel stage;
- RDNA3 zachowuje dotychczasową politykę. Emulacja split-LDS/cross-half
  pozostaje ograniczona do hostów z maksymalną falą 32, nie RDNA2.

Próg VGPR i liczba bloków to **heurystyka do pomiaru**, nie dowód obłożenia
sprzętowego. Nie wyliczamy scratch/occupancy w amdxc64 z liczby gościnnych
rejestrów ani z uproszczonej pojemności SIMD. Rzeczywisty register allocation,
rozmiar fali i scratch należy sprawdzić w ISA/RGP na Navi 21.

Nowa rewizja polityki RDNA2 to `52 44 4e 41 04 02 40 <relax>` (dla relax=1:
`52444e4104024001`). Format packa i `CACHE_ABI` cache-v3 się nie zmieniają,
lecz klucze/namespaces fali tak. **Nowy przebieg wymaga rozgrzania cache**;
nie wolno interpretować pierwszego cold runu jako regresji steady-state.
`VICTORY_WAVE32_RELAX=0` pozostaje drogą porównawczą bez relaksacji.

Nie znaleziono VOPD emitowanego przez DXIL ani RDNA3-only paddingu, który
można bezpiecznie usunąć z natywnej ścieżki RDNA2. Emulacje wymagane przez
semantykę guest/NVIDIA nie zostały skasowane pod etykietą „RDNA3 workaround”.

## 4. Workery PSO i optymalizacja DXIL

Topologia: `GetSystemCpuSetInformation`, unikalne `CoreIndex` grupy 0;
SMT rodzeństwo jest liczone raz. Wielogrupowe CPU są liczone zachowawczo.
Domyślnie max(4, physical-4), ale z pozostawieniem przynajmniej jednego
rdzenia na małych CPU, limitem dostępnej równoległości procesu i capem 64.
Nie jest to rezerwacja ani przypięcie rdzeni. Przy nieznanej topologii
pozostaje poprzedni konserwatywny limit z liczby logicznych procesorów.
Dla 14 fizycznych rdzeni bez SMT daje to **10 workerów**, nie 3.

`VICTORY_PIPELINE_WORKERS` nadal wygrywa. Screen-priority workers są częścią
tej samej puli, nie dodatkowymi wątkami. Limit slow early pipelines korzysta
z tej samej konfiguracji. Domyślny priorytet wszystkich compiler workers:
`THREAD_PRIORITY_BELOW_NORMAL`; `VICTORY_PIPELINE_LOWEST=1` zachowuje opcję
niższego priorytetu dla general workers. Nie zmieniono priorytetu procesu,
głównego wątku ani polityki affinity. Wewnętrzne wątki sterownika pozostają
pod kontrolą sterownika; nie obiecujemy braku ich konkurencji z grą.

DCE/folding/reuse już działa przed serializacją DXIL w `Shader::finish`:
`self.m.optimise(passes)` i `Module::optimise` (w tym `drop_dead`). Nie
uruchamiamy drugiego optymalizatora tuż przed Create*PipelineState i nie
przycinamy sygnatur bez przebudowy zgodnych metadanych/root signature.
Zachowane są dokładne istniejące maski/pass flags i fast-math oraz atrybucje
VGLALALA/ReVictory-RDNA3, ReTerryDavis/ReVIctory, Marvisak/VIctory.

## 5. Bariery, DCC, deskryptory

- Nowe `list.rs::coalesce_adjacent_uavs` usuwa jedynie powtórzone UAV dla
  tego samego zasobu lub UAV już pokryte przez poprzedzający null/global UAV
  **w sąsiednim ciągu jednego punktu synchronizacji**. Nie przekracza bariery
  transition/alias ani draw/dispatch. Nie usuwa lokalnego UAV przed globalnym.
- `HostList::transition` już pomija before==after i zachowuje tracking
  pierwszego użycia/prelude. Planer enhanced już eliminuje część read/read.
  Nie dodajemy kolejnego globalnego skipa UAV między dispatchami: bufory mogą
  współdzielić shadow storage, aliasy i adresowanie po surowych wskaźnikach.
- `host_texture_as` już maskuje flagi do PC 0xf, nie dodaje simultaneous
  access ani UAV wszystkim render targets. Wydzielono `pc_texture_flags` i
  dodano test, że plain RT zostaje plain RT, potrzebny colour UAV pozostaje,
  a depth UAV obsługuje istniejący twin. To utrwalenie poprawnego zachowania,
  nie rzekome „włączenie DCC”. DCC/Infinity Cache są decyzjami sterownika i
  wymagają liczników/capture; nie ma przenośnej flagi `DCC_ENABLE` w D3D12.
- `PendingCopies` istniało i już batchowało do jednego `CopyDescriptors`;
  zwiększono ograniczoną partię **64 -> 256 slotów**. Dla 256 kolejnych
  kopiowanych slotów: 1 zamiast 4 wywołań, bez nowej alokacji sterty (bufor
  dwóch tablic uchwytów rośnie z ok. 1 do 4 KiB na stosie). Tabele <=64 nie
  zyskują redukcji call count. Zachowane flush przy zmianie/restartach heap,
  kolejność kopii, twins i lifetime zasobów. Dotyczy użycia tej ścieżki przez
  tabele/port; nie zastępuje wszystkich CreateView/CopyDescriptors w rendererze.

## 6. Walidacja i następny kontrolowany pomiar

Dodane/rozszerzone testy: granice i bezpieczeństwo wave policy + klucz cache,
liczenie fizycznych rdzeni/SMT, limity workerów/override, sąsiednie UAV i
zachowanie granic alias/transition, buforowanie >64 deskryptorów, flagi RT,
jednostki timestampów i granice histogramu/percentyli oraz test D3D12
resolve/readback po istniejącym fence i odrzucenia niezłożonego nagrania.
Wait występuje wyłącznie w tym teście GPU, nie w profilerze.

W tym środowisku: parser składni 21 nowych/zmienionych plików Rust,
`git diff --check`, kontrola forward/reverse aplikacji wyizolowanego patcha
oraz porównanie odtworzonych plików bajt w bajt. Próba `cargo check --workspace
--locked` kończy się kodem 127 (`cargo: command not found`); brak lokalnych
`cargo`, `rustc`, `pwsh`, Windows/D3D12 oraz RX 6800 XT. **Testów Rust,
Clippy i GPU nie uruchomiono lokalnie.** Windows CI uruchomiono w PR #8.
Pierwszy run `47621479641` zgłosił dwa `items_after_test_module`; funkcje
`perf_snapshot` przeniesiono przed moduły testów, bez osłabienia lintów.
Run `47621821076` potwierdził obie konfiguracje Clippy i settings/check/release;
obie ścieżki testów doszły do końcowego xtask i wykryły literówkę nazwy zmiennej
logowania w tym dokumencie. Poprawiono ją na istniejące `VICTORY_STATS_LOG`,
bez zmiany testu zgodności przełączników. Końcowy status jest publikowany
w PR; nie utożsamiać go z walidacją sprzętową.

Na Windows przed pomiarami:

```powershell
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --all-features --locked -- --test-threads=1
cargo build --locked --release -p victory
```

Następnie ta sama trasa i ustawienia, rozgrzany cache dla każdej polityki:

1. Profiler off/on: oszacować narzut. Potwierdzić brak D3D12 debug-layer
   błędów queries i brak oczekiwań dodanych przez telemetry.
2. `VICTORY_PIPELINE_WORKERS=3` vs auto (10) vs 6; osobno startup i steady-state.
   Porównać p95/p99, PSO outstanding/active, czas opróżniania kolejki,
   working set/commit. Więcej workerów nie gwarantuje wyższego gameplay FPS.
3. Relax=0 vs 1; porównać obrazy, rozmiar fali/ISA, scratch i occupancy dla
   compute <64 / >=64 VGPR oraz CFG <=32 / >32. Sprawdzić maski 64-bit i LDS.
4. FSR 3.1.6 on/off, FG on/off: bazowy FPS oddzielnie od generowanego.
   GPU koszt generacji potwierdzić capturem providera, nie czasem CPU dispatchu.
5. `VICTORY_PORT_DESCRIPTORS=1`: liczba batch calls/slots, CPU bind, duże
   tabele i twins. Powtórzone terrain streaming + close z pracą w locie.
