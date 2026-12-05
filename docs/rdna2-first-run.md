# RX 6800 XT — audyt pierwszego uruchomienia i poprawki

## Status i granice wniosków

Sprzęt docelowy: RX 6800 XT `1002:73bf`, RDNA 2, 16 GB; CPU **14 fizycznych rdzeni, bez SMT, jeden kompleks**, Windows 10, Agility SDK 621, FSR 3.1.6 + FG.

To jest poprawka źródeł i diagnostyki, **nie potwierdzenie usunięcia awarii**. Dostępne były fragmenty logu, nie pełny `launcher-output.txt`, dump ani wadliwy shader/PSO. Ucięcie logu w okolicy klatki 64 nie dowodzi konkretnej przyczyny: możliwe są m.in. wyjątek sterownika, panic, abort, zakończenie z zewnątrz lub usunięcie urządzenia. Nie przypisuję winy 6–9 statycznym samplerom tylko dlatego, że taki był ostatni komunikat.

Liczba 78 100 oznaczała wpisy zindeksowane w pliku packed-cache, **nie trafienia w zgodny klucz**. Podobnie 969 wpisów biblioteki i `made=0` / `fresh=0` same nie dowodzą użycia PSO z RDNA 3. Poprzedni port zmieniał klucze wpisów, lecz nadal otwierał wspólne pliki. Obecna poprawka izoluje także same pliki.

## Zmiany moduł po module

Poniżej tylko zakres tej poprawki pierwszego uruchomienia. Poprzedni port i jego pozostałe pliki opisuje [rdna2-port.md](rdna2-port.md).

| Plik / moduł | Zmiana |
|---|---|
| `crates/victory-shader/src/emit/architecture.rs` | Wspólne ABI `ReVictory-RDNA2/cache-v3`; wersja sygnatury wave-policy 3. Nadal: architektura, próg 64 guest VGPR i bit włączenia relaksacji. Bez zmiany samego progu. |
| `crates/victory-shader/src/emit/mod.rs` | ABI dodane do fingerprintu translacji offline obok sygnatury wave-policy i dotychczasowych ustawień. |
| `crates/victory-shader/src/lib.rs` | `TRANSLATOR_VERSION=21`, wymuszający nowy zestaw również dla luźnych wpisów. |
| `crates/victory-gpu/src/shader_cache.rs` | ABI w hashu translacji online; osobny plik packed-cache dla architektury/polityki; walidowany 16-bajtowy nagłówek; oba skanery zaczynają za nagłówkiem; otwieranie odroczone do czasu ustalenia hosta. Log rozróżnia indeksowane wpisy od trafień. Testy nazw, ignorowania starego pliku i odmowy niezgodnego nagłówka. |
| `crates/victory-gpu/src/pipeline/library.rs` | Biblioteka bazowa, delta, `.next` oraz listy early/slow izolowane przez identyfikator adaptera i hash translacji. AMD również ma identyfikator PCI w nazwie. Brak fallbacku starej biblioteki. ABI w nazwach wpisów PSO. Bezpośrednie BEGIN/END dla load/create/store z thread ID, nazwą PSO i shaderami; zapis błędu create oraz uruchomienie istniejącego raportu przy HRESULT device-lost. Test izolacji blobów i nazw adapterów. |
| `crates/victory-gpu/src/pipeline/make.rs` | Klucz Pending obejmuje klucz translacji. BEGIN/END całej budowy PSO, klucz, shadery, thread ID i czas. Czytelny komunikat faktycznego stanu guardu, sprawdzenie powodzenia rejestracji VEH, bezpośredni zapis awarii przez watcher. Odmowa uruchomienia niezarejestrowanego zastępcy po wyczerpaniu 128 slotów. Mniejsza pula PSO; screen-only jest częścią, a nie dodatkiem do budżetu. |
| `crates/victory-gpu/src/pipeline/host.rs` | ROOT REQUEST z liczbą parametrów/samplerów i shaderami; BEGIN/END serializacji root signature oraz wywołania `CreateRootSignature`, z hashem deskryptora. Zachowane flagi, tabele, deduplikacja i walidacja root signature. |
| `crates/victory-gpu/src/pipeline/known.rs` | Komentarz seedowania samplerów wskazuje aktywny plik architektury/polityki zamiast starego wspólnego pliku. |
| `crates/victory-core/src/last_words.rs` | Nowe `breadcrumb`: kompletny rekord bez bufora użytkownika, bez mutexu tracing i bez duplikowania każdego rekordu na stderr, przez istniejące preotwarte uchwyty. Gwarantowany końcowy newline nawet po skróceniu do 1024 bajtów. Opcjonalne żądanie `FlushFileBuffers` przez `VICTORY_COMPILE_SYNC=1`. |
| `crates/victory-loader/src/crash.rs` | Istniejący panic hook zapisuje także last-words z ID wątku i wskazaniem rekordów PSO. Końcowy raport crash/panic żąda `sync_data`. Bez dokładania konkurencyjnego globalnego handlera. |
| `crates/victory-gpu/src/host.rs` | Loguje bajty wave-policy i faktyczne włączenie relaksacji. `VICTORY_D3D12_DRED=faults` działa również bez feature `diagnostics`; `light` i pełne markery pozostają diagnostyczne. Last-words przed zbieraniem device-removed i skrócone podsumowanie DRED; pełny raport nadal w dotychczasowym logu. |
| `crates/victory-core/src/workers.rs` | Jedna polityka Auto dla thin/helper/prep i funkcje limitów PSO/DirectStorage; testy także dla 14 CPU. To limity logicznych procesorów, nie zgadywanie topologii. |
| `crates/victory-gpu/src/cores.rs` | Pusty preferowany podzbiór opisany jako unrestricted, nie „brak rdzeni”. Bez fałszywego komunikatu o przypięciu do drugiego kompleksu. `registered_threads` nie udaje rozmiaru puli. Dodany test 14 jednorodnych rdzeni bez SMT i bez drugiego kompleksu. |
| `crates/victory-hle/src/modules/dstorage.rs` | Auto `logical/4`, 1–4 pracowników. Liczba ponownie otwieranych uchwytów pliku zgodna z liczbą pracowników. Jawne dodatnie `VICTORY_DSTORAGE_WORKERS` ograniczone do 64. |
| `crates/victory-hle/src/modules/apu.rs` | Auto audio `logical/6`, 1–4 zamiast stałych 4. Zachowane jawne `VICTORY_APU_THREADS` 1–16. |
| `crates/victory-gpu/src/shadow.rs` | Testy i komentarze helperów dostosowane do nowej wspólnej polityki; sam dobór domyślny już korzystał z `victory-core::workers`. |
| `apps/victory/src/launcher/choices.rs` | Oczekiwania testów Auto dostosowane do nowej polityki. Jawne profile Low/Medium/High/Max bez zmian. |
| `scripts/play.ps1` | Wzory thin/helper zgodne z runtime i launcherem: `/3` do 8 oraz `/6` do 4. |
| `crates/victory-loader/src/console_insn.rs` | CLWB: zamiast nieatomowego wypełniania bajtów NOP, dynamicznej długości wariant istniejącego CMPXCHG16B z odtworzeniem ochrony i `FlushInstructionCache`. Stub ClzeroLoop jest flushowany przed opublikowaniem skoku. Test zmiennej długości patcha, ponownego faultu w locie, sąsiednich bajtów, granicy 16 B i ochrony strony. Poprawione mylące komentarze dawnych env opt-outów i pierwszy komunikat „emulated”. |
| `.gitignore`, `scripts/portable/victory-settings.cmd`, `README.md`, `README.zh-CN.md`, `docs/rdna2-port.md`, ten raport | Aktualne limity, ABI i ograniczenia walidacji; doprecyzowanie CPU i komentarza release DRED; wyjątek ignore dla śledzonego raportu. |

## Dokładna izolacja cache

Dla RDNA 2 i włączonej relaksacji bajty wave-policy to:

```text
52 44 4e 41 03 02 40 01
```

Aktywny packed-store:

```text
shaders-pack-rdna2-v3-52444e4103024001.bin
```

Przy wyłączonej relaksacji ostatni bajt to `00`. RDNA 3 zmienia bajt architektury z `02` na `03`. Plik zawiera nagłówek ASCII `VSP3RDNA2policy3` (16 bajtów), potem dotychczasowe rekordy `[key32][length32LE][payload]`. Klucz rekordu nadal obejmuje pełne ustawienia translacji i kontener; nazwa pliku nie zastępuje walidacji klucza. Niezgodny/uszkodzony nagłówek nie jest po cichu nadpisywany: ostrzeżenie i fallback do nowych, kluczowanych luźnych wpisów.

Na RX 6800 XT nazwy biblioteki mają postać:

```text
host-pipelines-1002-73bf-rdna2-v3-<64-hex-translation-hash>.bin
host-pipelines-1002-73bf-rdna2-v3-<64-hex-translation-hash>.next
host-pipelines-1002-73bf-rdna2-v3-<64-hex-translation-hash>-delta.bin
host-pipelines-1002-73bf-rdna2-v3-<64-hex-translation-hash>-delta.next
host-pipelines-1002-73bf-rdna2-v3-<64-hex-translation-hash>-early.txt
slow-pipelines-1002-73bf-rdna2-v3-<64-hex-translation-hash>.txt
```

Hash uwzględnia ABI, wersję translatora, wave-policy i dotychczasowe efektywne ustawienia hosta/translacji. Zgodność blobu z wersją sterownika nadal sprawdza D3D12. Nie kasuję starych danych ani prywatnego cache sterownika. Stare `shaders-pack.bin` / `host-pipelines.bin` mogą pozostać na dysku, lecz nie są otwierane jako aktywne pliki ani migrowane do nowego namespace. Stare klucze warm-bad także nie pasują do nowego klucza Pending.

## Ochrona kompilatora i interpretacja logów

Stare `VICTORY_COMPILER_GUARD=0: not` było opisem **jak wyłączyć**, nie wartością środowiska. Brak zmiennej lub wartość inna niż `0` już wcześniej włączały guard. Teraz komunikat mówi `enabled=true` po udanej rejestracji, osobno raportując błędy instalacji i jawne wyłączenie.

Ochrona pozostaje ograniczona do AV dostępu poniżej `0x10000` na zarejestrowanym workerze w trakcie kompilacji. Handler tylko zapisuje atomiki, sygnalizuje watcher i parkuje uszkodzony wątek. Watcher oznacza PSO jako pominięte, zapisuje warm-bad i uruchamia zastępcę. **To nie jest SEH unwind, bezpieczne odzyskanie stanu sterownika ani izolacja procesu.** Nie rozszerzam łapania na dowolne wyjątki, błędy pamięci, fast-fail czy wewnętrzne wątki sterownika. Zaparkowany worker może nadal trzymać blokadę sterownika; w takim przypadku potrzebny jest dump/proces izolowany, nie kolejny catch-all VEH.

W logu szukać według `tid`, a nie tylko ostatniej globalnej linii:

```text
PSO BEGIN tid=... key=... shaders=[...]
PSO ROOT REQUEST tid=... params=... samplers=... compute=...
ROOT SERIALIZE BEGIN tid=... desc=...
ROOT DRIVER BEGIN tid=... desc=...
PSO DRIVER BEGIN tid=... began_us=... op=load/create/store name=... shaders=...
PSO DRIVER END tid=... began_us=...
PSO END tid=... key=... ok=... ms=...
```

Rekordy drivera mogą być zagnieżdżone (`make` → `create`); `began_us` umożliwia ich dopasowanie. BEGIN bez END wskazuje **operację w locie**, nie samodzielny dowód winy tego shadera. Przy równoległej kompilacji takich operacji może być kilka.

`breadcrumb` wykonuje bezpośredni synchroniczny `WriteFile`: nie ma bufora Rust/tracing do późniejszego opróżnienia. To pomaga przy awarii procesu; nie obiecuje trwałości przy utracie zasilania. `VICTORY_COMPILE_SYNC=1` dodatkowo żąda `FlushFileBuffers` po każdym rekordzie i może istotnie spowolnić zimną kompilację. Ustawiać do diagnostyki, nie pomiaru wydajności. Rekordy mają limit 1024 B; klucz/thread/name są przed listą shaderów. W trybie uruchamiania gry uchwyty otwiera istniejące `last_words::init`.

DRED opisuje usunięcie urządzenia/GPU, nie zwykły CPU AV w kompilatorze. `faults` zbiera adres/allocations bez markerów; `light` wymaga kompilacji z `diagnostics`. Nie włączam GPU-based validation w normalnym trybie.

## Budżet CPU

Wzory wykorzystują liczbę dostępnych procesorów logicznych i dzielenie całkowite:

| Pula | Auto | Ten CPU (14 fizycznych / 14 logicznych) |
|---|---|---:|
| list/thin | clamp(n/3, 1, 8) | 4 |
| helper/wide | clamp(n/6, 1, 4) | 2 |
| submit-prep | clamp(n/6, 1, 4) | 2 |
| PSO | clamp(n/4, 1, 6), screen-only wewnątrz limitu | 3 (2 general + 1 screen przy screens-first) |
| DirectStorage | clamp(n/4, 1, 4) | 3 |
| APU/audio | clamp(n/6, 1, 4) | 2 |

Są to niezależne, przeważnie uruchamiane na żądanie pule; suma **nie jest** globalnym semaforem CPU ani gwarancją braku oversubscription. Kod gry i sterownik mają własne wątki. Mniejsze limity są konserwatywnym punktem startowym, nie wynikiem benchmarku. Weryfikować także streaming i brak przerw audio.

Brak preferowanego podzbioru CPU na jednorodnym procesorze jest prawidłowy: scheduler może użyć całego process affinity. Nie tworzymy fikcyjnego CCD, nie stosujemy masek 9950X3D do tego CPU. `registered_threads=0` przy konfiguracji przed rejestracją workerów nie oznacza pustej puli. Zachowane `VICTORY_LANE_CORE=0`, `VICTORY_THIN_SPLIT=0`, ustawienia priorytetów i jawne profile/nadpisania. `VICTORY_TITLE_FREE=0` nadal respektuje maski zgłaszane przez grę; sama maska głównych wątków `0x3fff` obejmuje wszystkie 14 rdzeni.

## Instrukcje konsoli — co jest i nie jest gwarantowane

- CLWB jest zastępowany NOP atomowo, jeżeli cały patch mieści się w wyrównanym 16-bajtowym bloku i CPU ma CMPXCHG16B. Stary nieatomowy zapis usunięty.
- Monitorx → trzybajtowy NOP; Mwaitx → PAUSE + NOP. Ta ścieżka była już domyślna.
- Rozpoznany ClzeroLoop → skok do natywnych zwykłych zapisów zerujących osiem qwordów na linię 64 B, z zachowaniem rejestrów i semantyki końcowych flag. Nie jest to obietnica nowego SIMD/memset ani pomiar szybszego wariantu.
- Samodzielne CLZERO, nieobsługiwany układ pętli, patch przecinający granicę atomową, brak pamięci blisko kodu lub odmowa ochrony strony pozostają w emulacji. Nie dokładam nieatomowego fallbacku, bo inne wątki mogłyby wykonać częściowo zmienione instrukcje.
- Diagnostyczne liczniki `console CPU instructions that fault, a second` i licznik zastąpionych miejsc pozwalają znaleźć powracające wyjątki. Jeden pierwszy komunikat danego rodzaju sam nie dowodzi ich powtarzania.

## Audyt założeń GPU — wynik źródłowy

Sprawdzono ścieżki `victory-shader` (native parser, emit/lower, wave, host/fingerprint), `victory-dxil` (bitcode/optimizer), `victory-gpu` (PSO/root signature, resource/casting, descriptor, bariery i host setup). Nie jest to formalny dowód poprawności ani test sterownika.

- Parser FSPX w `victory-shader/src/native.rs` interpretuje **guest** VGPR granularity 4 dla Wave64 / 8 dla Wave32. To nie jest mnożnik dostępnego host VGPR ani założenie o „podwojonych VGPR RDNA 3”. Nie zmieniono go według nazwy karty.
- Wave32 relaxation na RDNA 2 nadal wymaga >=64 guest VGPR, LDS=0 i braku wykrytej komunikacji cross-half. Native Wave64 przypinany, gdy relaksacja jest niedozwolona. Split-wave z wymianą przez LDS ograniczony do `host_max_wave()==32`, nie wstrzykiwany na RX 6800 XT z Wave64. Analiza cross-half pozostaje istniejącą analizą translatora; próg 64 nie został sprzętowo dostrojony.
- Nie znaleziono generowania host AMD VOPD ani emitowania host ISA gfx11 w tych ścieżkach: wyjściem jest DXIL kompilowany przez sterownik. Wzmianki o RX 9070 XT/RDNA 3 w komentarzach pomiarowych nie są same kodem wyboru architektury.
- Root signature nadal ma flagi directly-indexed, deskryptory i statyczne samplery wynikające z shaderów. Nie dodano arbitralnego limitu „6 samplerów” ani usuwania samplerów w celu zamaskowania awarii. Nowe rekordy pozwalają powiązać hash root i PSO z shaderami.
- Bariery UAV/transition pozostawione. W szczególności targeted UAV barriers dla porównywanych buforów w `host.rs` nie są wyłączane dla RDNA 2. Sama liczba samplerów nie uzasadnia zmiany kolejności pamięci.
- `resource.rs::relaxed_format_casting` sprawdza OPTIONS12 oraz `ID3D12Device10`; próba `CreateCommittedResource3` ma istniejący fallback. Nie zakłada obsługi na podstawie RDNA 3/modelu GPU i nie została wymuszona bez capability check.
- `victory-dxil/src/bitcode/opt.rs` i `opt_tests.rs` pozostają bez zmian względem bazowego checkoutu. Zachowane OPT255, FP16, fast-math, FTZ/data flags, ustawienia FSR/FG, kontrola BAR/root reach i brak globalnego `target-cpu=native` / AVX-512.
- Zachowana atrybucja VGLALALA/ReVictory-RDNA3, ReTerryDavis/ReVIctory i Marvisak/VIctory oraz istniejąca informacja o pochodzeniu patchera z XCL.

## Walidacja i następny test

W tym środowisku Linux brak `cargo`, `rustc`, PowerShell, Windows D3D12 i RX 6800 XT. **Nie wykonano kompilacji/type-check, testów Rust/PowerShell ani próby sprzętowej.** Dodane testy Rust są do uruchomienia na Windows, nie przedstawiam ich jako zaliczonych.

Wykonane lokalnie:

- tree-sitter: składnia wszystkich 30 zmienionych/nowych plików Rust oraz 4 PowerShell — PASS;
- niezależne kontrole statyczne: zgodność długości nagłówka, offsetu obu skanerów, ABI/wave w kluczu, braku fallbacku biblioteki, spójności wzorów Rust/PowerShell, CRLF skryptów — PASS;
- brak zmian w dwóch plikach optymalizatora DXIL wskazanych wyżej — PASS;
- `git diff --check` — PASS.

Na Windows przed uruchomieniem:

```powershell
cargo check --workspace --locked
cargo test -p victory-core --locked
cargo test -p victory-gpu --locked
cargo test -p victory-loader --locked
cargo test -p victory --locked
cargo build --locked --release -p victory
cargo build --profile diag -p victory --features diagnostics
```

Do pierwszej próby diagnostycznej, w środowisku uruchamianego procesu:

```powershell
$env:VICTORY_COMPILER_GUARD = '1'
$env:VICTORY_D3D12_DRED = 'light' # build z diagnostics; w release użyj faults
$env:VICTORY_COMPILE_SYNC = '1' # tylko diagnostyka, wolniejsza kompilacja
```

Przy launcherze upewnić się, że jego wybrany profil nie nadpisuje ustawień; przy `play.ps1` wykorzystać istniejące `-More` do jawnych nadpisań. Użyć Auto albo usunąć stare jawne `VICTORY_THIN_THREADS`, `VICTORY_WIDE_THREADS`, `VICTORY_PIPELINE_WORKERS`, `VICTORY_DSTORAGE_WORKERS`, `VICTORY_APU_THREADS`, `VICTORY_SUBMIT_PREP_THREADS`, jeśli celem jest sprawdzenie nowych limitów.

Nie trzeba kasować starych cache. Potwierdzić w logu nowy plik packed-store, policy `03/02/40/01` (przy relaxation=1), nowy namespace host library oraz total=3 PSO. Zimna przebudowa jest spodziewana. Zarchiwizować pełny `launcher-output.txt`, log wskazany przez `VICTORY_LOG_FILE`, `crashes.log`, exit code i dump, jeżeli proces ponownie się zakończy. Następnie porównać niedomknięte BEGIN/END według thread ID i powtórzyć z cache ciepłym. Do pomiaru wydajności wyłączyć `VICTORY_COMPILE_SYNC` i porównać ten sam odcinek gry bez jednoczesnego zmieniania wave policy/FSR/FG.
