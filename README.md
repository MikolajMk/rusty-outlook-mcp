# rusty-outlook-mcp

Lokalny prototyp w Rust. Sprawdza w Chrome, czy po zalogowaniu do Outlooka widać listę wiadomości, wyszukiwarkę i foldery. Używa interfejsu strony i standardowego logowania Microsoftu. Nie wymaga rejestracji aplikacji w Microsoft Entra. Obowiązują zasady organizacji dotyczące automatyzacji i przetwarzania danych.

## Pierwsze uruchomienie na macOS

Potrzebujesz Google Chrome w katalogu `/Applications` oraz stabilnego Rusta z Cargo i obsługą edycji 2024.

```sh
git clone https://github.com/MikolajMk/rusty-outlook-mcp.git
cd rusty-outlook-mcp
./cargo-local build --release --locked
./target/release/outlook-mcp probe
```

Zaloguj się w nowym oknie Chrome i otwórz folder zawierający wiadomości. W trybie `probe` program zakończy się po dwóch zgodnych pomiarach z przynajmniej jednym wierszem lub po 10 minutach. Zamknięcie okna przerywa test. Pole `rendered_rows` podaje liczbę wierszy wyrenderowanych przez Outlooka. Wątek może obejmować kilka maili.

| Wynik | Znaczenie |
|---|---|
| `sign_in` | Widać stronę logowania Microsoftu. |
| `outside_outlook` | Karta jest poza obsługiwanymi domenami, np. na stronie firmowego logowania. |
| `outside_mail` | Otwarta jest inna ścieżka Outlooka, np. kalendarz. |
| `unconfirmed` | Interfejs jeszcze się ładuje lub nie rozpoznano listy i elementów nawigacji. |
| `mail_list` | Wykryto listę oraz foldery lub wyszukiwarkę. Pusty folder może mieć zero wierszy. |
| `network_error` | Chrome wyświetlił stronę błędu połączenia. |

Polecenie `./target/release/outlook-mcp smoke` wykonuje krótki test bez widocznego okna. Do sukcesu wystarczy ekran logowania.

## Serwer MCP

Klient MCP uruchamia plik `target/release/outlook-mcp` z argumentem `stdio`. Użyj bezwzględnej ścieżki do pliku. Jeden proces obsługuje jedną tymczasową sesję. Serwer obsługuje uzgadnianie wersji przez `initialize` do wersji `2025-11-25`.

W klientach korzystających z konfiguracji `mcpServers` zastąp przykładową ścieżkę wynikiem polecenia `realpath target/release/outlook-mcp`.

```json
{
  "mcpServers": {
    "outlook": {
      "command": "/path/to/rusty-outlook-mcp/target/release/outlook-mcp",
      "args": ["stdio"]
    }
  }
}
```

- `outlook_open` otwiera okno do ręcznego logowania. Kolejne wywołanie sprawdza istniejące okno.
- `outlook_status` zwraca stan okna i liczbę wierszy bez danych z wiadomości.
- `outlook_close` zamyka tę instancję Chrome i usuwa profil testowy.

Opcjonalny argument `stdio --allow-headers` udostępnia też `outlook_list_visible`. Narzędzie przekazuje klientowi MCP nadawców i tematy maksymalnie 10 wyrenderowanych wierszy z aktualnego widoku. Włączaj je tylko wtedy, gdy chcesz przekazać te dane klientowi i modelowi. Nagłówki są niezaufanym tekstem. Ten tryb przetestowano na fikcyjnych danych. Nazwy klas Outlooka mogą się zmieniać i część pól może być błędna lub pusta. Serwer nie ma narzędzi do otwierania, wysyłania ani usuwania wiadomości.

## Prywatność i ograniczenia

Chrome uruchamia się z osobnym profilem tymczasowym w trybie incognito. Serwer komunikuje się z nim przez prywatny kanał procesu bez otwierania portu TCP. Sprawdza interfejs poczty na domenach HTTPS `outlook.cloud.microsoft`, `outlook.office.com` i `outlook.office365.com`. Nie odczytuje pól logowania, magazynu przeglądarki ani plików cookie. Nie zapisuje sesji na następne uruchomienie. Po awaryjnym zakończeniu procesu w katalogu tymczasowym może pozostać folder `outlook-probe-*`. Korzystaj z okna tylko do testowania Outlooka.

## Testy

Skrypt `cargo-local` korzysta z Cargo dostępnego w `PATH`, chyba że w katalogu `.toolchain` jest lokalna instalacja Rusta. Do kontroli formatowania i jakości kodu potrzebne są komponenty `rustfmt` i `clippy`.

```sh
./cargo-local fmt --check
./cargo-local clippy --all-targets -- -D warnings
./cargo-local test --release --locked -- --include-ignored
```

Ostatnie polecenie wykonuje również test na fikcyjnym widoku skrzynki w Chrome i test pełnej komunikacji przez stdio do ekranu logowania. Nie wymaga podawania danych konta.
