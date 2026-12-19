# rusty-outlook-mcp

Lokalny serwer MCP dla Outlooka w przeglądarce na macOS. W osobnym oknie Chrome można sprawdzić stan skrzynki, pobrać nagłówki, wyszukać wiadomości i odczytać tekst z panelu podglądu. Serwer korzysta z interfejsu Outlook Web. To niezależny projekt, bez wsparcia Microsoftu.

**Otwieranie wiadomości może oznaczyć ją jako przeczytaną.** Serwer nie wysyła poczty, nie usuwa wiadomości i nie pobiera załączników. Używaj go tylko tam, gdzie organizacja zezwala na automatyzację i przekazanie danych do klienta MCP oraz modelu.

## Co zobaczy agent

W wersji 0.3 wybór zakresu określa, o co agent może prosić. Przed przekazaniem nagłówków lub tekstu zobaczysz lokalny podgląd w osobnym oknie Chrome. Zgoda dotyczy tylko pokazanego wyniku. Tak działa również tryb `--allow-headers`.

| Prośba agenta | Twoja decyzja w oknie lokalnym |
| --- | --- |
| Stan sesji | Bez dodatkowego pytania. Agent widzi m.in. liczbę wierszy w widoku. |
| Widoczne maile | Sprawdź filtr, nadawców, tematy i daty. Kliknięcie „Udostępnij raz” przekazuje te nagłówki agentowi. |
| Wyszukiwanie | Najpierw zatwierdzasz dokładny tekst wysyłany do Microsoftu. Potem osobno decydujesz o przekazaniu wyników agentowi. |
| Odczyt | Sprawdź nadawcę, temat i datę przed otwarciem. W drugim oknie sprawdź tekst przed udostępnieniem. Odmowa w drugim kroku nie cofnie otwarcia. |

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

## Połączenie z klientem MCP

Dla klientów obsługujących `mcpServers` użyj poniższej konfiguracji i zastąp ścieżkę wynikiem `realpath target/release/outlook-mcp`. Jeśli masz już inne serwery, dodaj tylko wpis `outlook`.

```json
{
  "mcpServers": {
    "outlook": {
      "command": "/path/to/rusty-outlook-mcp/target/release/outlook-mcp",
      "args": ["stdio", "--ask-access"]
    }
  }
}
```

Po połączeniu klienta wywołaj `outlook_open`. W trybie `--ask-access` najpierw zobaczysz lokalną stronę wyboru dostępu. Dopiero po wyborze przeglądarka przejdzie do Outlooka. Zaloguj się w oknie Microsoftu i wykonaj MFA. Nie przekazuj hasła, kodu ani danych sesji asystentowi.

| Argumenty serwera | Dostęp |
| --- | --- |
| `stdio` | Otwieranie, zamykanie i status. Bez danych z wiadomości. |
| `stdio --ask-access` | Wybór przy każdym otwarciu nowej sesji. Możesz zezwolić na sam status, nagłówki z wyszukiwaniem lub dodatkowo tekst. |
| `stdio --allow-headers` | Tylko lokalna lista z podglądem i zatwierdzeniem. Pomija wybór zakresu. W wersji 0.3 wyszukiwanie w Outlooku wymaga trybu `--ask-access`. |
| `stdio --demo` | Fikcyjna skrzynka w tle. Bez logowania i okien zatwierdzania. |

Każdy proces ma własne okno. Nie ma wspólnej sesji ani automatycznego logowania po restarcie. Wybór dostępu wygasa po 5 minutach oczekiwania. Sesja zamyka się po 15 minutach bez udanego pobrania danych i najpóźniej 30 minut od otwarcia okna. Status i błędy nie przedłużają dostępu. Łączny limit list, wyszukiwań i odczytów wynosi 6 prób na minutę i 30 na sesję. Limity prób nie dotyczą demo.

## Narzędzia

| Narzędzie | Zachowanie |
| --- | --- |
| `outlook_status` | Pokazuje stan i uprawnienia. Nie uruchamia Chrome. Liczba wierszy dotyczy aktualnego widoku, a nie całej skrzynki. |
| `outlook_open` | Otwiera osobne okno lub zwraca stan bieżącej sesji. |
| `outlook_list_visible` | Zwraca maksymalnie 10 wyrenderowanych nagłówków. Opcjonalne `query` filtruje lokalnie po nadawcy lub temacie. |
| `outlook_search` | Wpisuje `query` w wyszukiwarkę Outlooka i zmienia widok. Tekst zapytania trafia do Microsoftu. |
| `outlook_read` | Przyjmuje `id` z ostatniej listy lub wyszukiwania. Wymaga jednego rozpoznanego panelu wiadomości. Może zmienić status przeczytania. |
| `outlook_close` | Zamyka sesję, usuwa profil tymczasowy i unieważnia identyfikatory. |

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
| `access_denied` | Operacja wykracza poza wybraną zgodę. Tylko właściciel może wybrać nowy zakres po zamknięciu sesji. |
| `review_denied`, `review_expired` | Wynik nie został przekazany. Nie ponawiaj automatycznie. Sprawdź w Outlooku, czy wyszukiwanie lub otwarcie już nastąpiło. |
| `rate_limited` | Zatrzymaj kolejne wywołania. Po wykorzystaniu limitu sesji właściciel może rozpocząć nową. |
| `stale_id` | Pobierz nową listę i sprawdź, czy zgadza się nadawca i temat. |
| `search_unavailable`, `search_unconfirmed` | Sprawdź wynik ręcznie w oknie Outlooka i użyj `outlook_list_visible`. |
| `reading_pane_unconfirmed` | Sprawdź panel odczytu. Nie zakładaj, że wiadomość pozostała nieprzeczytana. |

Osobne polecenia diagnostyczne `smoke` i `probe` łączą się z Microsoftem. Pierwsze sprawdza ekran logowania. Drugie czeka do 10 minut na ręczne logowanie i dwa zgodne pomiary widoku z przynajmniej jednym wierszem. Żadne z tych poleceń nie jest wywoływane przez zestaw testów.

## Testy i bezpieczeństwo

```sh
scripts/check       # formatowanie, Clippy, kompilacja i testy z Chrome
scripts/check 5     # pięć pełnych przebiegów
cargo audit --deny warnings
```

Skrypt wymaga komponentów `rustfmt` i `clippy`. Skorzysta z lokalnej instalacji w `.toolchain` lub z Cargo w `PATH`. Audyt wymaga `cargo-audit`. GitHub Actions sprawdza zależności i uruchamia testy bez logowania. Szczegóły dotyczące danych i uprawnień zawiera [SECURITY.md](SECURITY.md).

Projekt czerpie wzorce lokalnych uprawnień, demo oraz testów klienta z [rusty-teams-mcp](https://github.com/kijewskimateusz/rusty-teams-mcp/tree/main/crates/teams-mcp).
