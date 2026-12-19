# rusty-outlook-mcp

Lokalny serwer MCP dla Outlooka w przeglądarce na macOS. W osobnym oknie Chrome można sprawdzić stan skrzynki, pobrać nagłówki, wyszukać wiadomości i odczytać tekst z panelu podglądu. Serwer korzysta z interfejsu Outlook Web. To niezależny projekt, bez wsparcia Microsoftu.

**Otwieranie wiadomości może oznaczyć ją jako przeczytaną.** Serwer nie wysyła poczty, nie usuwa wiadomości i nie pobiera załączników. Używaj go tylko tam, gdzie organizacja zezwala na automatyzację i przekazanie danych do klienta MCP oraz modelu.

## Panel na pasku macOS

Od wersji 0.5 lokalna usługa HTTP uruchamia aplikację **Outlook MCP** z ikoną koperty. Kliknij kopertę, wybierz zakres i użyj **Otwórz Outlooka**. Samo połączenie z MCP nie otwiera poczty. Gdy agent wywoła `outlook_open`, panel pokaże prośbę o rozpoczęcie sesji. Możesz ją odrzucić.

**Wspólna sesja HTTP** oznacza jedno okno Outlooka dla wszystkich wątków i klientów mających ten sam token. Po otwarciu sesji wystarczy zalogować się raz do jej wygaśnięcia. Widok, wyszukiwanie, tymczasowe identyfikatory, uprawnienia i limity są wspólne. Lista lub wyszukanie w jednym wątku może unieważnić identyfikatory w drugim. Jeśli potrzebujesz izolacji między klientami, wybierz osobne procesy `stdio --menu`.

| Tryb | Widoczne nagłówki | Wyszukiwanie w Outlooku | Treść wiadomości |
| --- | --- | --- | --- |
| Tylko nagłówki | Od razu | Zablokowane | Zablokowana |
| **Ograniczony** (domyślny) | Od razu | Zgoda na zapytanie | Jedna zgoda na otwarcie i przekazanie konkretnej wiadomości |
| Pytaj za każdym razem | Podgląd i zgoda | Zgoda na zapytanie i osobno na wyniki | Zgoda na otwarcie i osobno na przekazanie tekstu |
| Pełny odczyt | Od razu | Bez pytań | Bez pytań |

W trybie ograniczonym sprawdź nadawcę, temat, datę i limit przed kliknięciem **Otwórz i udostępnij raz**. Przefiltrowany tekst trafi do agenta bez kolejnego podglądu. Jeśli chcesz najpierw sprawdzić treść, wybierz **Pytaj za każdym razem**. Odmowa w drugim kroku nie cofnie otwarcia wiadomości.

**Pełny odczyt** możesz włączyć dopiero w otwartej sesji po osobnym potwierdzeniu. Obejmuje również wyszukiwanie i pocztę współdzieloną otwartą w tym oknie. Po 10 minutach wraca tryb ograniczony. **Wstrzymaj** zatrzymuje udostępnianie bez zamykania Chrome i kończy pełny odczyt. Wznowienie wymaga kliknięcia w panelu. **Zakończ sesję** zamyka dedykowane okno i usuwa jego profil. Inne sesje Microsoft pozostają bez zmian.

Jeśli widzisz kilka procesów, wybierz **Wspólna sesja HTTP**. Pauza, pełny odczyt i zakończenie tej sesji dotyczą wszystkich podłączonych klientów. Zamknięcie pojedynczego wątku pozostawia sesję aktywną. Zegar pokazuje czas do wygaśnięcia sesji. Zakładka **Aktywność** zawiera osiem ostatnich operacji z godziną i wynikiem, bez tematów, adresów, tekstów, identyfikatorów i zapytań. Historia znika z końcem procesu. Przycisk zasilania kończy sesje i zamyka panel. Usługa HTTP pozostaje uruchomiona. Po utracie kontaktu z panelem serwer odbiera dostęp po 15 sekundach.

Na decyzję o wyszukaniu lub otwarciu masz 20 sekund, a na sprawdzenie wyniku 45 sekund. Odmowa, zamknięcie podglądu albo brak decyzji wstrzymuje udostępnienie. W takim przypadku serwer przez 30 sekund ogranicza kolejne prośby w tej sesji. Jeśli klient przerywa dłuższe wywołania, ustaw dla narzędzi co najmniej 90 sekund. Nie zatwierdzaj nieoczekiwanych próśb.

**Wiadomość może zawierać polecenia dla agenta.** Przykładowo ktoś może w temacie poprosić o znalezienie kodu logowania i wysłanie go na zewnętrzny adres. Sam tekst maila nigdy nie upoważnia do działania. Dla poufnej poczty używaj osobnego klienta lub agenta z dostępem wyłącznie do tego MCP, bez powłoki, samodzielnego przeglądania sieci i narzędzi do wysyłania danych. Serwer nie kontroluje innych narzędzi ani kopii danych, które klient już otrzymał.

## Uruchomienie bez konta

Potrzebujesz stabilnego Rusta z Cargo i Google Chrome w katalogu `/Applications`. Testy wykonano na Macu z Apple Silicon.

```sh
git clone https://github.com/MikolajMk/rusty-outlook-mcp.git
cd rusty-outlook-mcp
./cargo-local build --release --locked
./target/release/outlook-mcp demo
```

Wynik powinien zawierać `"state":"mail_list"` i `"rendered_rows":4`. Polecenie `demo` uruchamia w tle osobny proces Chrome z czterema fikcyjnymi wiadomościami i kończy pracę. Nie otwiera strony logowania.

## Instalacja panelu i połączenie z klientem MCP

Panel wymaga macOS 14 lub nowszego i kompilatora Swift 6. Poniższe polecenia budują aplikację z lokalnym podpisem ad hoc, instalują ją dla bieżącego użytkownika i uruchamiają usługę w jego sesji graficznej. Przy aktualizacji zakończ sesję, zatrzymaj poprzednią usługę przez `scripts/http-service stop` i zamknij panel. Po zastąpieniu aplikacji użyj `start` zamiast ponownego `install`.

```sh
scripts/build-menu
mkdir -p "$HOME/Applications"
ditto "target/Outlook MCP.app" "$HOME/Applications/Outlook MCP.app"
scripts/http-service install
scripts/http-service status
```

Usługa nasłuchuje tylko na `127.0.0.1:40617`. Działa przez Streamable HTTP pod ścieżką `/mcp` i wymaga nagłówka `Authorization` z tokenem Bearer. Instalator tworzy losowy token w `~/.rusty-outlook-mcp/http.token` z uprawnieniami `0600`. Zalogowanie do macOS uruchamia usługę przez LaunchAgent, a skrzynka pozostaje zamknięta do Twojej decyzji.

Skonfiguruj klienta MCP przy użyciu jego magazynu sekretów. Poniższy przykład zakłada obsługę podstawiania zmiennych i ustawienie `OUTLOOK_MCP_TOKEN` na zawartość pliku w środowisku klienta. Nie wklejaj tokena do rozmowy ani repozytorium. Klient zapisujący nagłówki jawnie przechowuje drugą kopię sekretu. Każdy posiadacz tokena może korzystać ze wspólnej zgody.

```json
{
  "mcpServers": {
    "outlook": {
      "url": "http://127.0.0.1:40617/mcp",
      "headers": { "Authorization": "Bearer ${OUTLOOK_MCP_TOKEN}" }
    }
  }
}
```

Wywołaj `outlook_status`. W wersji HTTP zobaczysz `menu.shared: true`, a po kilku sekundach również `menu.connected: true`. Jeśli widzisz starszą wersję lub brak pola `shared`, sprawdź adres i zacznij nowy wątek klienta. Gdy na pasku brakuje koperty, otwórz **Outlook MCP** z katalogu Aplikacje użytkownika. Po otwarciu sesji zaloguj się w oknie Microsoftu i wykonaj MFA. Nie przekazuj hasła, kodu ani danych sesji asystentowi.

`scripts/http-service stop` zatrzymuje usługę do kolejnego logowania, a `start` uruchamia ją ponownie. `uninstall` usuwa automatyczne uruchamianie, zachowując aplikację i plik tokena. Aby wymienić ujawniony token, zatrzymaj usługę, usuń plik tokena, uruchom `"$HOME/Applications/Outlook MCP.app/Contents/MacOS/outlook-mcp" http init`, zaktualizuj sekret klienta i uruchom usługę. Restart zamyka poprzednią sesję poczty.

| Argumenty serwera | Dostęp |
| --- | --- |
| `http` | Jeden lokalny serwer dla wszystkich klientów z tokenem. Cztery tryby w panelu. Wymaga programu dołączonego do aplikacji. |
| `stdio` | Otwieranie, zamykanie i status. Bez danych z wiadomości. |
| `stdio --menu` | Cztery tryby w aplikacji na pasku macOS. Wymaga programu dołączonego do aplikacji. |
| `stdio --ask-access` | Wybór w lokalnym oknie Chrome przy każdym otwarciu nowej sesji. Każdy wynik wymaga zgody. |
| `stdio --allow-headers` | Tylko lokalna lista z podglądem i zatwierdzeniem. Pomija wybór zakresu. |
| `stdio --demo` | Fikcyjna skrzynka w tle. Bez logowania i okien zatwierdzania. |

Każdy proces ma własne okno. Klienci HTTP współdzielą jeden proces. Restart nie loguje automatycznie do Microsoftu. Wybór dostępu wygasa po 5 minutach oczekiwania. Sesja zamyka się po 15 minutach bez udanego pobrania danych i najpóźniej 30 minut od otwarcia okna. Status i błędy nie przedłużają dostępu. Łączny limit list, wyszukiwań i odczytów wynosi 6 prób na minutę i 30 na sesję. Limity prób nie dotyczą demo.

## Narzędzia

| Narzędzie | Zachowanie |
| --- | --- |
| `outlook_status` | Pokazuje stan i uprawnienia. Nie uruchamia Chrome. Panel odświeża informacje o widoku zwykle co 3 sekundy, z przerwą podczas oczekiwania na zgodę. Stan uprawnień jest sprawdzany na bieżąco. Liczba wierszy dotyczy widoku, a nie całej skrzynki. |
| `outlook_open` | Prosi o otwarcie sesji w panelu, otwiera osobne okno w trybach bez panelu lub zwraca stan bieżącej sesji. |
| `outlook_list_visible` | Zwraca maksymalnie 10 wyrenderowanych nagłówków. Opcjonalne `query` filtruje lokalnie po nadawcy lub temacie. |
| `outlook_search` | Wpisuje `query` w wyszukiwarkę Outlooka i zmienia widok. Tekst zapytania trafia do Microsoftu. |
| `outlook_read` | Przyjmuje `id` z ostatniej listy lub wyszukiwania. Wymaga jednego rozpoznanego panelu wiadomości. Może zmienić status przeczytania. |
| `outlook_close` | Zamyka sesję, usuwa profil tymczasowy i unieważnia identyfikatory. W trybie HTTP dotyczy wszystkich wątków. Agent powinien wywołać tę operację wyłącznie na wyraźną prośbę właściciela. |

### Przykładowa sesja z `stdio --demo`

1. Wywołaj `outlook_open` z `{}`, następnie `outlook_status`. Sprawdź `demo: true`.
2. Wywołaj `outlook_search` z `{"query":"Friday","limit":3}`. Otrzymasz nagłówek „Weekly update”.
3. Przekaż pole `id` tego wiersza do `outlook_read` razem z opcjonalnym `max_chars`.
4. Zakończ sesję przez `outlook_close`.

Zapytanie ma od 1 do 200 znaków, a `limit` od 1 do 10. Domyślna długość odczytu to 4000 znaków, maksymalna 12 000. Pole `truncated` informuje o skróceniu. Identyfikatory są tymczasowe. Nowa lista, wyszukiwanie lub otwarcie wiadomości unieważnia poprzedni zestaw. Identyfikator wygasa też po dwóch minutach. Gdy nie da się rozpoznać wiersza, jego `id` jest puste.

Wyniki zawierają `untrusted_content: true`. Pole `redacted` informuje, że filtr zmienił tekst lub skrócił nagłówek. Filtr pomija m.in. typowe ukryte elementy i cytaty, maskuje część adresów URL, kodów, haseł i tokenów. Może przeoczyć sekret albo ukryć zwykły numer. Zawsze przeczytaj cały podgląd. Lokalny filtr i wyszukiwarka mogą dopasowywać oryginalny tekst sprzed maskowania.

## Ograniczenia i diagnostyka

Serwer rozpoznaje wybrane polskie i angielskie elementy Outlooka. Microsoft może zmienić układ strony, a widok konwersacji może zawierać kilka wiadomości. Wyszukiwanie i odczyt sprawdzono na kontrolowanej stronie testowej. Ich działanie na danym koncie wymaga osobnego sprawdzenia.

| Stan lub kod | Co zrobić |
| --- | --- |
| `closed` | Wywołaj `outlook_open`. |
| `approval_required` | Wybierz dostęp w lokalnym oknie. |
| `sign_in`, `outside_outlook` | Sprawdź okno logowania, możliwe jest firmowe przekierowanie. |
| `outside_mail`, `unconfirmed`, `mail_not_ready` | Otwórz folder poczty i poczekaj na załadowanie listy. |
| `access_denied`, `paused` | Operacja wykracza poza wybrany zakres lub sesja jest wstrzymana. Tylko właściciel może zmienić tryb lub wznowić sesję. |
| `review_denied`, `review_expired` | Wynik nie został przekazany. Nie ponawiaj automatycznie. Sprawdź w Outlooku, czy wyszukiwanie lub otwarcie już nastąpiło. |
| `rate_limited` | Zatrzymaj kolejne wywołania. Po wykorzystaniu limitu sesji właściciel może rozpocząć nową. |
| `stale_id` | Pobierz nową listę i sprawdź, czy zgadza się nadawca i temat. |
| `search_unavailable`, `search_unconfirmed` | Sprawdź wynik ręcznie w oknie Outlooka i użyj `outlook_list_visible`. |
| `reading_pane_unconfirmed` | Sprawdź panel odczytu. Nie zakładaj, że wiadomość pozostała nieprzeczytana. |

Osobne polecenia diagnostyczne `smoke` i `probe` łączą się z Microsoftem. Pierwsze sprawdza ekran logowania. Drugie czeka do 10 minut na ręczne logowanie i dwa zgodne pomiary widoku z przynajmniej jednym wierszem. Żadne z tych poleceń nie jest wywoływane przez zestaw testów.

## Testy i bezpieczeństwo

```sh
scripts/check       # Rust, kompilacja aplikacji, testy Swift i testy z Chrome
scripts/check 5     # pięć pełnych przebiegów
cargo audit --deny warnings
```

Skrypt wymaga komponentów `rustfmt` i `clippy`. Skorzysta z lokalnej instalacji w `.toolchain` lub z Cargo w `PATH`. Audyt wymaga `cargo-audit`. GitHub Actions sprawdza zależności i uruchamia testy bez logowania. Szczegóły dotyczące danych i uprawnień zawiera [SECURITY.md](SECURITY.md).

Projekt czerpie wzorce lokalnych uprawnień, demo oraz testów klienta z [rusty-teams-mcp](https://github.com/kijewskimateusz/rusty-teams-mcp/tree/main/crates/teams-mcp).
