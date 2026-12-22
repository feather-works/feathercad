//! A página inicial (o antigo `pagina-inicial.ts`): Novo, Abrir, e à esquerda Recentes ou Projetos; os desenhos em lista
//! (nome, aberto em, tipo, local) ou em miniaturas. Tudo local: recentes e pastas ficam no `inicio.json`.

use std::collections::HashMap;
use std::path::PathBuf;

use feather_ui::tema::*;
use feathercad_io::inicio::ItemDeArquivo;
use pelicano::{
    button, column, container, horizontal_space, mouse_area, row, scrollable, svg, text, tooltip, Align, Border, Color, Element, Font, Length, Padding, Space, Status, Style, Svg, Theme,
    TooltipPosition,
};

use crate::arquivos;
use crate::idioma::t;

#[derive(Debug, Clone)]
pub enum MsgInicio {
    /// `false` = Recentes; `true` = Projetos (a coluna das pastas).
    Secao(bool),
    Navegar(Option<String>),
    /// O mouse entrou numa linha/cartão (o caminho) ou saiu: mostra o ✕ e o realce só nela, como o `:hover` do TS.
    Sobre(Option<String>),
    Visao(&'static str),
    Abrir(PathBuf),
    TirarRecente(String),
    AdicionarProjeto,
    ProjetoEscolhido(Option<PathBuf>),
    TirarProjeto(String),
    Miniatura(String, Option<String>),
}

pub struct Inicio {
    /// Na seção Projetos (senão, Recentes).
    pub secao_projetos: bool,
    /// O projeto escolhido na seção Projetos.
    pub onde: Option<String>,
    /// A linha (ou cartão) sob o mouse.
    pub sobre: Option<String>,
    pub recentes: Vec<(ItemDeArquivo, u64)>,
    pub projetos: Vec<String>,
    pub da_pasta: Vec<ItemDeArquivo>,
    pub erro: Option<String>,
    /// Miniaturas já feitas (`None` = sem o que mostrar) e as pedidas, com a data do arquivo de quando foram pedidas.
    pub miniaturas: HashMap<String, (u64, Option<Svg>)>,
}

impl Inicio {
    pub fn novo() -> Inicio {
        let mut i = Inicio { secao_projetos: false, onde: None, sobre: None, recentes: Vec::new(), projetos: Vec::new(), da_pasta: Vec::new(), erro: None, miniaturas: HashMap::new() };
        i.recarregar();
        i
    }

    pub fn recarregar(&mut self) {
        self.erro = None;
        self.recentes = arquivos::recentes();
        self.projetos = arquivos::preferencias().projetos;
        self.da_pasta = match &self.onde {
            Some(p) => feathercad_io::inicio::listar_pasta(std::path::Path::new(p)).unwrap_or_else(|e| {
                self.erro = Some(e);
                Vec::new()
            }),
            None => Vec::new(),
        };
    }

    fn itens(&self) -> Vec<(&ItemDeArquivo, Option<u64>)> {
        match (self.secao_projetos, &self.onde) {
            (false, _) => self.recentes.iter().map(|(i, em)| (i, Some(*em))).collect(),
            (true, Some(_)) => self.da_pasta.iter().map(|i| (i, None)).collect(),
            (true, None) => Vec::new(),
        }
    }

    /// As miniaturas que faltam ou são de antes da última gravação do arquivo (para o app pedir em segundo plano),
    /// marcadas como pedidas. A velha fica na tela até a nova chegar.
    pub fn faltando(&mut self) -> Vec<String> {
        let faltam: Vec<(String, u64)> = self
            .itens()
            .iter()
            .filter(|(i, _)| self.miniaturas.get(&i.caminho).is_none_or(|(quando, _)| *quando != i.modificado_ms))
            .map(|(i, _)| (i.caminho.clone(), i.modificado_ms))
            .collect();
        for (c, quando) in &faltam {
            self.miniaturas.entry(c.clone()).or_default().0 = *quando;
        }
        faltam.into_iter().map(|(c, _)| c).collect()
    }

    pub fn view<'a, M: Clone + 'static>(&'a self, visao: &'a str, f: impl Fn(MsgInicio) -> M + Copy + 'a, novo: M, abrir: M, aviso: Option<&'a str>, largura: f32) -> Element<'a, M> {
        let lateral = column![
            container(text(t("app.nome")).size(14).font(Font::SEMIBOLD)).padding(Padding { top: 0.0, right: 18.0, bottom: 10.0, left: 18.0 }),
            container(acao(t("inicio.abrir"), abrir)).padding([0u16, 18]),
            container(acao(t("inicio.novo"), novo)).padding([0u16, 18]),
            Space::new(0, 8),
            column![nav(t("inicio.navegacao.recentes"), !self.secao_projetos, f(MsgInicio::Secao(false))), nav(t("inicio.navegacao.projetos"), self.secao_projetos, f(MsgInicio::Secao(true)))],
        ]
        .spacing(10)
        .padding(Padding { top: 22.0, right: 0.0, bottom: 0.0, left: 0.0 });
        let mut tela = row![container(lateral).width(220).height(Length::FILL).style(|_| Style::default().background(COR_CROMO())), linha_vertical()];
        if self.secao_projetos {
            tela = tela.push(self.coluna_de_projetos(f)).push(linha_vertical());
        }
        let titulo = match (&self.onde, self.secao_projetos) {
            (_, false) => t("inicio.recentes.titulo"),
            (Some(p), true) => std::path::Path::new(p).file_name().map_or_else(|| p.clone(), |n| n.to_string_lossy().into_owned()),
            (None, true) => t("inicio.projetos.titulo"),
        };
        let visoes = row([("lista", "☰"), ("grade", "▦")].into_iter().map(|(v, simbolo)| {
            let b = button(text(simbolo).size(15)).padding([4u16, 8]).style(estilo_visao(visao == v)).on_press(f(MsgInicio::Visao(v)));
            tooltip(b, t(&format!("inicio.visao.{v}")), TooltipPosition::Bottom).into()
        }))
        .spacing(2);
        let itens = self.itens();
        let corpo: Element<'a, M> = if itens.is_empty() {
            let vazio = match (&self.onde, self.secao_projetos) {
                (_, false) => t("inicio.recentes.vazio"),
                (Some(_), true) => t("inicio.projetos.semDesenhos"),
                (None, true) if self.projetos.is_empty() => t("inicio.projetos.vazio"),
                (None, true) => t("inicio.projetos.escolha"),
            };
            container(text(vazio).size(13).color(COR_TEXTO_MUTED())).padding([30u16, 4]).into()
        } else if visao == "grade" {
            // O que sobra ao lado das colunas da esquerda e das margens.
            let livre = largura - if self.secao_projetos { 560.0 } else { 300.0 };
            self.grade(&itens, colunas_da_grade(livre), f)
        } else {
            self.lista(&itens, largura >= 1000.0, f)
        };
        let mut conteudo = column![row![text(titulo).size(18), horizontal_space(), visoes].align(Align::Center), scrollable(corpo).height(Length::FILL)].spacing(14);
        if let Some(a) = aviso.or(self.erro.as_deref()) {
            conteudo = conteudo.push(text(a.to_string()).size(12).color(COR_ERRO()));
        }
        tela = tela.push(container(conteudo).width(Length::FILL).height(Length::FILL).padding(Padding { top: 22.0, right: 28.0, bottom: 0.0, left: 28.0 }));
        container(tela).width(Length::FILL).height(Length::FILL).style(|_| Style::default().background(COR_FUNDO_JANELA())).into()
    }

    /// A coluna do meio na seção Projetos: as pastas, a escolhida marcada, e "Adicionar pasta".
    fn coluna_de_projetos<'a, M: Clone + 'static>(&'a self, f: impl Fn(MsgInicio) -> M + Copy + 'a) -> Element<'a, M> {
        let mut lista = column![];
        for p in &self.projetos {
            let nome = std::path::Path::new(p).file_name().map_or_else(|| p.clone(), |n| n.to_string_lossy().into_owned());
            let ativo = self.onde.as_deref() == Some(p);
            let sob = self.sobre.as_deref() == Some(p);
            let mut linha = row![barra(ativo, 32.0), text(nome).size(13).width(Length::FILL).ellipsis()].spacing(15).align(Align::Center);
            if sob {
                let tirar = button(text("✕").size(11).color(COR_TEXTO_MUTED())).padding([0u16, 6]).style(estilo_mini).on_press(f(MsgInicio::TirarProjeto(p.clone())));
                linha = linha.push(tooltip(tirar, t("inicio.projetos.remover"), TooltipPosition::Right));
            }
            let fundo = if ativo || sob { Some(COR_PAINEL()) } else { None };
            let celula = container(linha).width(Length::FILL).padding(Padding { top: 0.0, right: 8.0, bottom: 0.0, left: 0.0 }).style(move |_| fundo.map_or_else(Style::default, |c| Style::default().background(c)));
            lista = lista.push(mouse_area(celula).on_press(f(MsgInicio::Navegar(Some(p.clone())))).on_enter(f(MsgInicio::Sobre(Some(p.clone())))).on_exit(f(MsgInicio::Sobre(None))));
        }
        let mais = button(text(t("inicio.projetos.adicionar")).size(13).color(COR_TEXTO_MUTED())).width(Length::FILL).padding([6u16, 10]).style(estilo_acao).on_press(f(MsgInicio::AdicionarProjeto));
        let coluna = column![
            container(text(t("inicio.projetos.titulo")).size(18)).padding(Padding { top: 0.0, right: 18.0, bottom: 12.0, left: 18.0 }),
            scrollable(lista).height(Length::Shrink),
            container(mais).padding([10u16, 18]),
        ]
        .padding(Padding { top: 22.0, right: 0.0, bottom: 0.0, left: 0.0 });
        container(coluna).width(260).height(Length::FILL).style(|_| Style::default().background(COR_PAINEL_FAIXA())).into()
    }

    fn lista<'a, M: Clone + 'static>(&'a self, itens: &[(&'a ItemDeArquivo, Option<u64>)], larga: bool, f: impl Fn(MsgInicio) -> M + Copy + 'a) -> Element<'a, M> {
        let recentes = !self.secao_projetos;
        let quando = if recentes { t("inicio.colunas.aberto") } else { t("inicio.colunas.criadoEm") };
        // As colunas da tabela do TS (largura proporcional), com o fio entre os títulos.
        let mut titulos = vec![(t("inicio.colunas.nome"), 3), (quando, 3), (t("inicio.colunas.tipo"), if larga { 2 } else { 3 })];
        // Na janela estreita o local sai (está na dica da linha) para a data caber inteira.
        if recentes && larga {
            titulos.push((t("inicio.colunas.local"), 4));
        }
        let mut cab = row![].height(32).align(Align::Center);
        for (rotulo, peso) in titulos.iter().cloned() {
            cab = cab.push(row![container(text(rotulo).size(13)).padding([0u16, 10]).width(Length::FILL), linha_vertical()].width(Length::Fill(peso)).height(Length::FILL).align(Align::Center));
        }
        if recentes {
            cab = cab.push(Space::new(48, 0));
        }
        let cab = container(cab).width(Length::FILL).style(|_| Style::default().background(COR_PAINEL()));
        let linhas = itens.iter().map(|(i, em)| {
            let sob = self.sobre.as_deref() == Some(i.caminho.as_str());
            let celula = |s: String, peso: u16| container(text(s).size(13).ellipsis()).padding([8u16, 10]).width(Length::Fill(peso));
            let nome = row![text("╱").size(13).color(COR_AZUL_ACENTO()).width(22), text(i.nome.clone()).size(13).ellipsis()];
            let mut r = row![
                container(nome).padding([8u16, 10]).width(Length::Fill(3)),
                celula(em.or(i.criado_ms).map_or_else(|| "—".into(), arquivos::data), 3),
                celula(t(&format!("inicio.tipos.{}", i.tipo)), if larga { 2 } else { 3 }),
            ]
            .align(Align::Center);
            if recentes {
                if larga {
                    r = r.push(celula(i.pasta.clone(), 4));
                }
                let tirar: Element<'a, M> = if sob {
                    tooltip(button(text("✕").size(11).color(COR_TEXTO_MUTED())).padding([0u16, 6]).style(estilo_mini).on_press(f(MsgInicio::TirarRecente(i.caminho.clone()))), t("inicio.tirarDaLista"), TooltipPosition::Left).into()
                } else {
                    Space::new(0, 0).into()
                };
                r = r.push(container(tirar).center().width(48).height(Length::Shrink));
            }
            let fundo = sob.then(COR_PAINEL_FAIXA);
            let linha = column![
                container(r).width(Length::FILL).style(move |_| fundo.map_or_else(Style::default, |c| Style::default().background(c))),
                linha_horizontal()
            ];
            let caminho = PathBuf::from(&i.caminho);
            tooltip(
                mouse_area(linha).on_double_click(f(MsgInicio::Abrir(caminho))).on_enter(f(MsgInicio::Sobre(Some(i.caminho.clone())))).on_exit(f(MsgInicio::Sobre(None))),
                i.caminho.clone(),
                TooltipPosition::Bottom,
            )
            .into()
        });
        column(std::iter::once(cab.into()).chain(linhas)).into()
    }

    fn grade<'a, M: Clone + 'static>(&'a self, itens: &[(&'a ItemDeArquivo, Option<u64>)], colunas: usize, f: impl Fn(MsgInicio) -> M + Copy + 'a) -> Element<'a, M> {
        let cartoes: Vec<Element<'a, M>> = itens
            .iter()
            .map(|(i, em)| {
                let imagem: Element<'a, M> = match self.miniaturas.get(&i.caminho) {
                    Some((_, Some(s))) => svg(s.clone()).width(Length::FILL).height(100).into(),
                    _ => text("╱").size(38).color(COR_AZUL_ACENTO()).into(),
                };
                let sob = self.sobre.as_deref() == Some(i.caminho.as_str());
                let cartao = column![
                    container(imagem).center().height(100).style(|_| Style::default().background(COR_FUNDO_JANELA())),
                    text(i.nome.clone()).size(13).ellipsis(),
                    text(em.or(i.criado_ms).map_or_else(|| "—".into(), arquivos::data)).size(11).color(COR_TEXTO_MUTED()),
                ]
                .spacing(4);
                let borda = if sob { COR_AZUL_ACENTO() } else { COR_BORDA() };
                let cartao = container(cartao).padding(10).width(Length::FILL).style(move |_| Style::default().background(COR_PAINEL_FAIXA()).border(Border::rounded(3.0).color(borda, 1.0)));
                let area = mouse_area(cartao).on_double_click(f(MsgInicio::Abrir(PathBuf::from(&i.caminho)))).on_enter(f(MsgInicio::Sobre(Some(i.caminho.clone())))).on_exit(f(MsgInicio::Sobre(None)));
                // O nome cortado (e a pasta) aparecem na dica, como na lista.
                tooltip(area, i.caminho.clone(), TooltipPosition::Bottom).into()
            })
            .collect();
        let mut linhas = column![].spacing(14);
        let mut it = cartoes.into_iter().peekable();
        while it.peek().is_some() {
            let mut linha: Vec<Element<'a, M>> = it.by_ref().take(colunas).collect();
            // A última linha fica com cartões do mesmo tamanho das outras.
            while linha.len() < colunas {
                linha.push(Space::new(Length::FILL, 0).into());
            }
            linhas = linhas.push(row(linha).spacing(14));
        }
        // A folga da direita é da barra de rolagem.
        container(linhas).padding(Padding { right: 12.0, ..Padding::ZERO }).into()
    }
}

/// Quantos cartões cabem lado a lado sem espremer a miniatura e a data.
fn colunas_da_grade(livre: f32) -> usize {
    ((livre + 14.0) / (150.0 + 14.0)).clamp(1.0, 5.0) as usize
}

/// O botão Abrir/Novo da lateral: só a borda fina, que acende no destaque com o mouse.
fn acao<'a, M: Clone + 'static>(rotulo: String, m: M) -> Element<'a, M> {
    button(text(rotulo).size(13)).width(Length::FILL).padding([8u16, 12]).style(estilo_acao).on_press(m).into()
}

fn estilo_acao(_: &Theme, s: Status) -> Style {
    let borda = if matches!(s, Status::Hovered | Status::Pressed) { COR_AZUL_ACENTO() } else { COR_BORDA() };
    Style::default().border(Border::rounded(2.0).color(borda, 1.0)).text_color(COR_TEXTO())
}

fn estilo_mini(_: &Theme, s: Status) -> Style {
    let st = Style::default();
    if matches!(s, Status::Hovered | Status::Pressed) {
        st.text_color(COR_TEXTO())
    } else {
        st
    }
}

fn estilo_visao(ativo: bool) -> impl Fn(&Theme, Status) -> Style {
    move |_, s| {
        let st = Style::default().text_color(if ativo { COR_TEXTO() } else { COR_TEXTO_MUTED() });
        if ativo {
            st.background(COR_AZUL_FUNDO()).border(Border::default().color(COR_AZUL_ACENTO(), 1.0))
        } else if matches!(s, Status::Hovered) {
            st.text_color(COR_TEXTO())
        } else {
            st
        }
    }
}

/// Recentes/Projetos: a barra de 3 px do destaque à esquerda e o fundo de painel no item ativo.
fn nav<'a, M: Clone + 'static>(rotulo: String, ativo: bool, m: M) -> Element<'a, M> {
    let rotulo = text(rotulo).size(13).font(if ativo { Font::SEMIBOLD } else { Font::DEFAULT }).color(if ativo { COR_TEXTO() } else { COR_TEXTO_MUTED() });
    let item = container(row![barra(ativo, 36.0), rotulo].spacing(15).align(Align::Center))
        .width(Length::FILL)
        .style(move |_| if ativo { Style::default().background(COR_PAINEL()) } else { Style::default() });
    mouse_area(item).on_press(m).into()
}

fn barra<'a, M: 'a>(ativo: bool, altura: f32) -> Element<'a, M> {
    let cor = if ativo { COR_AZUL_ACENTO() } else { Color::TRANSPARENT };
    container(Space::new(3, altura)).style(move |_| Style::default().background(cor)).into()
}

fn linha_vertical<'a, M: 'a>() -> Element<'a, M> {
    container(Space::new(1, Length::FILL)).height(Length::FILL).style(|_| Style::default().background(COR_BORDA())).into()
}

fn linha_horizontal<'a, M: 'a>() -> Element<'a, M> {
    container(Space::new(Length::FILL, 1)).width(Length::FILL).style(|_| Style::default().background(COR_BORDA())).into()
}

#[cfg(test)]
mod testes {
    #[test]
    fn a_grade_se_ajusta_a_largura() {
        assert_eq!([100.0, 240.0, 500.0, 980.0, 3000.0].map(super::colunas_da_grade), [1, 1, 3, 5, 5]);
    }
}
