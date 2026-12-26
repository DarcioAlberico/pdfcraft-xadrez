# Notas para o PdfCraft original (upstream)

**Status:** uma correção em área do upstream (`crates/cos`) feita no fork, à espera da decisão D24 do `plano-analise-9.md` (levar ou não ao `storytold/pdfcraft` na próxima sincronização). Nada aqui foi enviado ao upstream.

**Histórico de revisões:** 2026-12-26 — sincronização com o upstream `a4a84089`. 2026-12-25 — sincronização com o upstream `5843caa8`. 2026-12-24 — sincronização com o upstream `e8577e80` (0.23.1). 2026-11-11 — primeira versão, com o `/ID` dos documentos novos (plano A9, G1).

Cada nota diz o defeito, a correção no fork, o teste e o que o upstream veria de diferente. O fork não abre PR no upstream (o `upstream` tem push desativado, `blueprint.md` D3); a nota é o material para quem decidir levar.

## `/ID` dos documentos criados do zero (plano A9, G1; achado A4-03)

- **Defeito.** `cos::writer::ensure_id` fazia o hash de uma amostra (1 byte a cada `len/4096`, mais os últimos 64) dos bytes do **arquivo de origem**. Um documento montado do zero (`Document::new_empty`: extrair, dividir, combinar) não tem bytes de origem, e o hash com a semente fixa de `SaveOptions::default()` é uma constante: todo PDF que o PdfCraft cria sai com `/ID [<9BA0D5AAD0617164A1D073B0D8C7DCD9> …]`. Leitores e programas que usam o `/ID[0]` como identidade tomam arquivos diferentes por um só.
- **Correção no fork.** O `/ID` novo é um digest de 128 bits de **todos** os bytes escritos antes da seção de referência cruzada (no salvamento incremental, o original e a revisão nova), com a semente; mesma entrada → mesmo `/ID`. Linear, sem dependência nova, não criptográfico (a ISO 32000-2 §14.4 pede um identificador único na prática). Um arquivo que já tem `/ID` o mantém, como antes.
- **Arquivos:** `crates/cos/src/writer.rs` (`ensure_id`, `id_digest`). Teste: `crates/cos/tests/writer.rs`, `new_documents_get_an_identifier_from_the_bytes_written` (páginas diferentes → `/ID` diferentes; mesmos bytes → mesmo `/ID`; um byte diferente no meio de 200 KB → outro `/ID`).
- **O que muda para o upstream.** Os PDFs novos deixam de compartilhar o `/ID`; os bytes de saída de todo salvamento sem `/ID` mudam (testes que fixem bytes de saída teriam de ser refeitos — no fork, nenhum fixava). Os arquivos já gravados com a constante continuam com ela (o `/ID[0]` é permanente); o fork os trata como sem `/ID` só nas próprias lojas de xadrez (`DocKeys::KNOWN_CONSTANT_ID`), o que não é parte do upstream.

## Pendentes da D24 (não corrigidos aqui)

- O `/ID[1]` nunca muda numa regravação; a ISO 32000-2 §14.4 pede que mude a cada atualização.
- O "Automático" do Tamanho da interface ignora o Tamanho do texto do Windows (`apps/pdfcraft/src/text_scale.rs` lê só o GNOME; achado R5-10).

## Sincronização de 2026-12-24 (`ec0a9650` → `e8577e80`, 0.23.1)

O fork fez merge de tudo o que o upstream publicou de 2026-10-19 a 2026-12-24. O que ficou decidido, para a próxima vez:

- **Versões duplicadas:** onde os dois lados tinham a mesma coisa (grade do Combinar, painéis encaixáveis, barra de modos, catálogos de idiomas, Preferências, menus), ficou a do upstream. As telas de xadrez passaram a usar o encaixe dele: `PanelId::Chess` e `PanelId::Moves` em `crates/ui-egui/src/panels/side_panels.rs`, a página "Chess" em `dialogs/preferences.rs`.
- **Ficou do fork:** o xadrez inteiro, a borracha e a faca, `crates/ui-egui/src/widgets.rs` e `theme.rs` (só as telas de xadrez os usam), `EDITION` e o `BUILD`, o `/ID` acima, `vendor/hayro-interpret` (`vendor/README.md`) e `vendor/egui-wgpu`, que o `Cargo.toml` da raiz também aplica ao egui do `storytold/egui`.
- **Traduções:** os catálogos vêm do repositório `craft-i18n` (`CRAFT_I18N_DIR`); os `src/i18n/*.tsv` do fork têm só as frases do xadrez, da borracha e da faca, somadas por `crates/ui-egui/build.rs`.
- **Não entrou:** os logos do ArtCraft (`docs/brand/`) e a consulta de versões novas: o comando diz de onde vêm as versões do fork, e a preferência de consultar ao abrir não aparece (`updates::FORK`).
- **Corrigido em área do upstream:** os botões que só mostram um ícone (Salvar, Imprimir, Próxima página, a coluna de zoom) diziam o nome do comando em inglês em qualquer idioma; agora dizem o da linha do menu (`commands/catalog.rs`, `state_of`). O upstream tem o mesmo defeito.
- **Leitura dos livros comparada:** 16 páginas do meio de cada um dos 38 livros do `bench38`, na 1.2.0 e na 1.3.0 (`chess_document`): 21.012 lances válidos, 485 marcados e 854 diagramas nas duas. Mudam os parágrafos (8.614 → 8.691: os itens de uma lista saem separados), as ligaduras ("ﬁnally" → "finally"), um cavalo preto antes lido como branco, e notas soltas como "(1 ponto)", que ficam no texto e não entram mais como comentário da partida.
- **Automações do GitHub:** os workflows novos do upstream (`nightly*`, `fuzz`, `cache-prune`, `house-rules`, `notify-services`, `sonarcloud`) ficaram de fora: o fork não tem CI, os antigos estão desativados no GitHub e os novos nasceriam ligados.
- **Testes:** os do upstream e os do fork ficam em um binário por crate, `tests/it/`.

## Sincronização de 2026-12-25 (`e8577e80` → `5843caa8`, edição 1.3.1)

Onze commits em quatro arquivos, sem conflito:

- **Exportar tabelas (#7304):** `crates/export/src/layout.rs` — um parágrafo longe da tabela não entra mais nela como cabeçalho ou total.
- **Texto vertical (#7280):** `crates/edit/src/text/rewrite.rs` — formatar só uma parte de uma coluna de texto vertical é recusado, em vez de desarrumar a coluna.
- **Xadrez:** nenhum dos dois trechos é usado pela leitura dos livros nem pelas exportações do xadrez (o DOCX e o RTF delas saem de `reading_flow`).

## Sincronização de 2026-12-26 (`5843caa8` → `a4a84089`, edição 1.4.1)

129 commits (sem contar os merges) em 126 arquivos, três conflitos:

- **`panels/side_panels.rs`, `set_shown`:** ficou a versão do upstream, com o caso do painel encaixado na borda do documento (#11133), e o fork continua a fechar a lista de lances junto da coluna em que ela está (`chess_dock::close_moves_with`), agora antes dos dois modos de fechar.
- **`crates/edit/src/tests.rs`** e **`parity/acrobat-features.toml`:** os dois lados acrescentaram; ficaram os dois.
- **Leitura das fontes:** `crates/fonts/src/pdf.rs` mudou a procura do glifo nas fontes não simbólicas com tabela Mac Roman (#10000). É o trecho que a leitura dos livros usa; ver a comparação abaixo.
- **Leitura dos livros comparada:** 16 páginas do meio de cada um dos 38 livros do `bench38`, na 1.4.0 e nesta (`chess_document`, sem as cifras, correções e PGNs guardados): os 38 documentos e os 38 PGNs saem iguais byte a byte (608 páginas, 21.128 lances válidos, 489 marcados, 852 diagramas).
