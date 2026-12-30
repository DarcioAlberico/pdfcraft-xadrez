# Ajuda do xadrez — o que ficou velho

A ajuda em PDF (`Ajuda - Ferramentas de Xadrez.pdf`) descreve a versão e o build que a capa dela nomeia: `1.4.0`, build `fa93152 2026-12-26`, refeita no passo A9-E1 (e no A9-E1c, com a Biblioteca, no A9-E1d, com o F7, o X1b, o N10c e a versão, para a 1.1.0, com o tamanho do tabuleiro, para a 1.2.0, com o tabuleiro no painel inteiro, para a 1.3.2, com a janela nova do original, e para a 1.4.0, com as erratas do livro). A fonte é [`ajuda.html`](ajuda.html), nesta pasta; [`README.md`](README.md) diz como refazer o PDF e onde ficam as figuras e os geradores. O texto da ajuda anterior (31/10, build `cc2d484c`) fica em [`texto-2026-10-31.txt`](texto-2026-10-31.txt).

Cada passo do plano A9 (`../plano-analise-9.md`) que muda algo visível corrige `ajuda.html` no mesmo PR ou acrescenta aqui uma linha com o capítulo que ficou velho (os capítulos são os da ajuda refeita). A próxima revisão da ajuda refaz as capturas a partir desta lista e a esvazia.

| Passo | PR | Capítulo da ajuda | O que mudou |
|---|---|---|---|
| Conflitos com o PGN do livro inteiro | #478, #479 | 1, 6 | O texto já está na fonte (com o **Desfazer**); faltam a figura do menu **Xadrez** (item novo **Listar os conflitos com o PGN do livro…**), a do diálogo e o PDF novo. |
| Casas que os lances corrigem | #PRNUM | 4 | O texto já está na fonte; falta o PDF novo (sem figura). |
