# Ajuda do xadrez — o que ficou velho

A ajuda em PDF (`Ajuda - Ferramentas de Xadrez.pdf`) descreve a versão e o build que a capa dela nomeia: `1.3.2`, build `45041d3 2026-12-25`, refeita no passo A9-E1 (e no A9-E1c, com a Biblioteca, no A9-E1d, com o F7, o X1b, o N10c e a versão, para a 1.1.0, com o tamanho do tabuleiro, para a 1.2.0, com o tabuleiro no painel inteiro, e para a 1.3.2, com a janela nova do original). A fonte é [`ajuda.html`](ajuda.html), nesta pasta; [`README.md`](README.md) diz como refazer o PDF e onde ficam as figuras e os geradores. O texto da ajuda anterior (31/10, build `cc2d484c`) fica em [`texto-2026-10-31.txt`](texto-2026-10-31.txt).

Cada passo do plano A9 (`../plano-analise-9.md`) que muda algo visível corrige `ajuda.html` no mesmo PR ou acrescenta aqui uma linha com o capítulo que ficou velho (os capítulos são os da ajuda refeita). A próxima revisão da ajuda refaz as capturas a partir desta lista e a esvazia.

| Passo | PR | Capítulo da ajuda | O que mudou |
|---|---|---|---|
| Erratas do livro no app (A9-N19) | #473 | 3 (o menu **Mais ações de xadrez**) | O texto já está nos dois HTML; faltam refazer os dois PDFs, a figura `05-mais-acoes.png` / `05-more-actions.png` (o menu ganhou **Listar as erratas do livro…**) e uma figura do diálogo. |
