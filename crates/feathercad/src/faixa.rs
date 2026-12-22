//! A faixa (Ribbon) como **dado**: abas → painéis → botões (o antigo `src/ui/ribbon-dados.ts`). Aba nova entra aqui sem
//! tocar nas outras. `comando` = nome interno no motor; `acao` = coisa da interface; nenhum dos dois = "em breve"
//! (desabilitado). Textos: `ribbon.abas.<id>`, `ribbon.paineis.<id>`, `ribbon.botoes.<id>.rotulo/dica`.

use feather_ui::tema::{estilo_aba_faixa, estilo_botao_grande, estilo_botao_pequeno, estilo_dica, COR_BORDA, COR_PAINEL_FAIXA, COR_TEXTO_MUTED};
use pelicano::{
    button, column, container, mouse_area, opaque, row, stack, text, tooltip, vertical_rule, Align, Border, Captured, DrawCx, Element, Event, EventCx, LayoutCx, Length, Limits, Node, Padding, Point,
    Rect, Size, Space, Style, TooltipPosition, Widget,
};
use std::cell::RefCell;

use crate::idioma::t;

pub struct Botao {
    pub id: &'static str,
    pub comando: Option<&'static str>,
    pub simbolo: &'static str,
    pub pequeno: bool,
    pub acao: Option<&'static str>,
    /// Não é botão: é um controle da faixa (camada atual, cor…), que o app fabrica.
    pub widget: Option<&'static str>,
}

pub struct Painel {
    pub id: &'static str,
    pub botoes: &'static [Botao],
    /// A ação do "lançador" (↘) no canto do painel.
    pub lancador: Option<&'static str>,
}

pub struct Aba {
    pub id: &'static str,
    pub paineis: &'static [Painel],
}

const fn g(id: &'static str, comando: &'static str, simbolo: &'static str) -> Botao {
    Botao { id, comando: Some(comando), simbolo, pequeno: false, acao: None, widget: None }
}
const fn p(id: &'static str, comando: &'static str, simbolo: &'static str) -> Botao {
    Botao { id, comando: Some(comando), simbolo, pequeno: true, acao: None, widget: None }
}
/// Ação da interface, botão grande (`pequeno` = falso) ou pequeno.
const fn a(id: &'static str, acao: &'static str, simbolo: &'static str, pequeno: bool) -> Botao {
    Botao { id, comando: None, simbolo, pequeno, acao: Some(acao), widget: None }
}
/// Ainda não existe (desabilitado, com a dica "em breve").
const fn e(id: &'static str, simbolo: &'static str, pequeno: bool) -> Botao {
    Botao { id, comando: None, simbolo, pequeno, acao: None, widget: None }
}
const fn w(id: &'static str) -> Botao {
    Botao { id, comando: None, simbolo: "", pequeno: true, acao: None, widget: Some(id) }
}
const fn painel(id: &'static str, botoes: &'static [Botao]) -> Painel {
    Painel { id, botoes, lancador: None }
}

pub const ABAS: &[Aba] = &[
    Aba {
        id: "inicio",
        paineis: &[
            painel(
                "desenhar",
                &[
                    g("linha", "linha", "╱"),
                    g("polilinha", "polilinha", "⌇"),
                    g("circulo", "circulo", "◯"),
                    g("arco", "arco", "◠"),
                    p("retangulo", "retangulo", "▭"),
                    p("elipse", "elipse", "⬭"),
                    p("hachura", "hachura", "▨"),
                    a("hachura_padrao", "hachura_padrao", "▩", true),
                    p("3dface", "3dface", "⬡"),
                    p("caixa3d", "caixa3d", "⬚"),
                    p("elevacao", "elevacao", "⇡"),
                ],
            ),
            painel(
                "modificar",
                &[
                    p("mover", "mover", "✥"),
                    p("copiar", "copiar", "⧉"),
                    p("esticar", "esticar", "⇔"),
                    p("girar", "girar", "↻"),
                    p("espelhar", "espelhar", "⇋"),
                    p("escala", "escala", "⤡"),
                    p("aparar", "aparar", "✂"),
                    p("deslocar", "deslocar", "⫽"),
                    p("estender", "estender", "⇥"),
                    p("concordancia", "concordancia", "⌒"),
                    p("matriz", "matriz", "⁙"),
                    p("apagar", "apagar", "✕"),
                    p("explodir", "explodir", "✸"),
                ],
            ),
            painel(
                "anotacao",
                &[
                    g("texto", "texto", "A"),
                    g("cota", "cota", "⟷"),
                    p("cota_alinhada", "cota_alinhada", "⤢"),
                    p("cota_raio", "cota_raio", "R"),
                    p("cota_diametro", "cota_diametro", "Ø"),
                    p("chamada", "chamada", "↗"),
                    p("tabela", "tabela", "▦"),
                ],
            ),
            painel("camadas", &[a("propriedades_camada", "camadas", "≣", false), w("camadaAtual"), p("tornar_atual", "tornar_atual", "✔"), p("igualar_camada", "igualar_camada", "⇉")]),
            painel("bloco", &[g("inserir", "inserir", "⧉"), p("criar_bloco", "criar_bloco", "⊞"), e("editar_bloco", "✎", true)]),
            Painel { id: "propriedades", botoes: &[g("igualar_propriedades", "igualar_propriedades", "⇶"), w("propCor"), w("propEspessura"), w("propTipo")], lancador: Some("propriedades") },
            painel("grupos", &[g("agrupar", "agrupar", "▣")]),
            painel("utilitarios", &[g("medir", "medir", "📏"), g("contar", "contar", "#")]),
            painel("area_transferencia", &[g("colar", "colar", "📋"), p("copiar_area", "copiar_area", "⎘"), p("recortar", "recortar", "✂")]),
        ],
    },
    Aba { id: "inserir", paineis: &[painel("folha", &[a("folha_inserir", "folha_inserir", "▭", false), a("folha_escala", "folha_escala", "⤡", false), a("folha_carimbo", "folha_carimbo", "✎", false)])] },
    Aba {
        id: "anotar",
        paineis: &[
            painel("texto", &[g("anot_texto", "texto", "A")]),
            painel("cotas", &[g("anot_cota", "cota", "⟷"), p("anot_cota_alinhada", "cota_alinhada", "⤢"), p("anot_cota_raio", "cota_raio", "R"), p("anot_cota_diametro", "cota_diametro", "Ø")]),
            painel("chamada", &[g("anot_chamada", "chamada", "↗")]),
            painel("tabela", &[g("anot_tabela", "tabela", "▦")]),
            painel("marcacao", &[g("anot_medir", "medir", "📏"), g("anot_contar", "contar", "#")]),
        ],
    },
    // Só o que o motor faz: cilindro, extrusão, união… abriam a Caixa 3D ou a Elevação. As restrições paramétricas não existem.
    Aba { id: "modelo3d", paineis: &[painel("primitivas3d", &[g("m3d_caixa3d", "caixa3d", "⬚")])] },
    Aba {
        id: "exibir",
        paineis: &[
            painel("vistas", &[a("exib_enquadrar", "vista_ajustar", "⛶", false), a("exib_zoom_mais", "zoom_mais", "+", true), a("exib_zoom_menos", "zoom_menos", "−", true)]),
            painel("interface", &[a("exib_propriedades", "propriedades", "☰", false), a("exib_camadas", "camadas", "≣", true), a("exib_monitor", "monitor", "📈", true)]),
            painel("tema", &[a("exib_tema", "alternar_tema", "◑", false)]),
        ],
    },
    Aba {
        id: "gerenciar",
        paineis: &[
            painel("personalizacao", &[a("geren_configuracoes", "configuracoes", "⚙", false), a("geren_mcp", "mcp", "🤖", true)]),
            painel("desenho_geren", &[a("geren_unidades", "unidades", "📐", false), e("geren_limpar", "🧹", true)]),
        ],
    },
    Aba {
        id: "saida",
        paineis: &[
            painel("exportar", &[a("saida_pdf", "exportar_pdf", "📄", false), a("saida_dxf", "salvar_dxf", "💾", true), a("saida_dxf_r12", "salvar_dxf_r12", "💾", true), a("saida_fcdz", "salvar_fcdz", "💾", true)]),
            painel("impressao", &[a("saida_folhas", "folha_inserir", "▭", false)]),
        ],
    },
    Aba {
        id: "colaborar",
        paineis: &[
            painel("nuvem", &[a("colab_mcp", "mcp", "🤖", false), e("colab_ia", "✨", true)]),
            painel("compartilhar", &[a("colab_exportar", "exportar_pdf", "📄", false), a("colab_sobre", "sobre", "ℹ", true)]),
        ],
    },
];

/// As mensagens que a faixa manda (o app as traduz para as suas).
#[derive(Debug, Clone)]
pub enum Pedido {
    Aba(usize),
    Comando(&'static str),
    Acao(&'static str),
    /// Abre (ou fecha, com `None`) o painel recolhido por falta de largura.
    Painel(Option<usize>),
}

fn botao<'a, M: Clone + 'a>(b: &'static Botao, ativo: bool, f: &impl Fn(Pedido) -> M) -> Element<'a, M> {
    let rotulo = t(&format!("ribbon.botoes.{}.rotulo", b.id));
    let dica = match (b.comando, b.acao) {
        (None, None) => t("ribbon.embreve"),
        _ => t(&format!("ribbon.botoes.{}.dica", b.id)),
    };
    let msg = b.comando.map(Pedido::Comando).or(b.acao.map(Pedido::Acao)).map(f);
    let corpo: Element<'a, M> = if b.pequeno {
        row![crate::icones::icone(b.id, 16.0, b.simbolo), text(rotulo).size(11).no_wrap()].spacing(5).align(Align::Center).into()
    } else {
        column![crate::icones::icone(b.id, 24.0, b.simbolo), text(rotulo).size(11).no_wrap()].spacing(3).align(Align::Center).into()
    };
    let controle = button(corpo).padding(if b.pequeno { [2u16, 6] } else { [4u16, 8] }).on_press_maybe(msg);
    let controle = if b.pequeno { controle.style(estilo_botao_pequeno(ativo)) } else { controle.style(estilo_botao_grande(ativo)) };
    tooltip(controle, dica, TooltipPosition::Bottom).padding([4, 6]).style(estilo_dica).into()
}

fn painel_view<'a, M: Clone + 'a>(p: &'static Painel, ferramenta: &str, f: &impl Fn(Pedido) -> M, widget: &impl Fn(&'static str) -> Element<'a, M>) -> Element<'a, M> {
    let ativo = |b: &Botao| b.comando == Some(ferramenta);
    let mut itens = row![].spacing(2).align(Align::Center);
    let mut pilha = column![].spacing(1);
    let mut na_pilha = 0;
    for b in p.botoes {
        let el = match b.widget {
            Some(id) => widget(id),
            None => botao(b, ativo(b), f),
        };
        if b.pequeno {
            pilha = pilha.push(el);
            na_pilha += 1;
            if na_pilha == 3 {
                itens = itens.push(std::mem::replace(&mut pilha, column![].spacing(1)));
                na_pilha = 0;
            }
        } else {
            itens = itens.push(el);
        }
    }
    if na_pilha > 0 {
        itens = itens.push(pilha);
    }
    let mut rotulo = row![text(t(&format!("ribbon.paineis.{}", p.id))).size(11).no_wrap().color(COR_TEXTO_MUTED())].spacing(4).align(Align::Center);
    if let Some(l) = p.lancador {
        rotulo = rotulo.push(button(text("↘").size(10)).padding([0u16, 3]).style(estilo_botao_pequeno(false)).on_press(f(Pedido::Acao(l))));
    }
    container(column![container(itens).height(Length::FILL).align_y(Align::Center), rotulo].align(Align::Center).spacing(2)).padding([4u16, 10]).into()
}

/// O painel que não coube: um botão com o nome dele e ▾, que o abre por baixo da faixa.
fn painel_recolhido<'a, M: Clone + 'a>(p: &'static Painel, i: usize, ferramenta: &str, f: &impl Fn(Pedido) -> M) -> Element<'a, M> {
    let b = &p.botoes[0];
    let ativo = p.botoes.iter().any(|b| b.comando == Some(ferramenta));
    let nome = format!("{} ▾", t(&format!("ribbon.paineis.{}", p.id)));
    let corpo = column![crate::icones::icone(b.id, 24.0, b.simbolo), text(nome).size(11).no_wrap()].spacing(3).align(Align::Center);
    let abrir = button(corpo).padding([4u16, 6]).style(estilo_botao_grande(ativo)).on_press(f(Pedido::Painel(Some(i))));
    row![container(abrir).height(Length::FILL).align_y(Align::Center).padding([0u16, 2]), vertical_rule(1.0).color(COR_BORDA())].into()
}

/// Onde cada painel ficou na janela, para o recolhido abrir embaixo do próprio botão.
pub type Lugares = RefCell<Vec<Rect>>;

/// Os painéis lado a lado, sem rolagem: os que não cabem na largura são recolhidos, do último para o primeiro.
struct Encaixe<'a, M> {
    /// (inteiro, recolhido)
    paineis: Vec<(Element<'a, M>, Element<'a, M>)>,
    recolhidos: RefCell<Vec<bool>>,
    lugares: &'a Lugares,
}

impl<M> Encaixe<'_, M> {
    fn a_vista(&self) -> Vec<&dyn Widget<M>> {
        self.paineis.iter().zip(&*self.recolhidos.borrow()).map(|((i, r), recolhido)| if *recolhido { r.widget() } else { i.widget() }).collect()
    }
}

impl<M> Widget<M> for Encaixe<'_, M> {
    fn size(&self) -> (Length, Length) {
        (Length::FILL, Length::Fixed(92.0))
    }
    fn layout(&self, cx: &mut LayoutCx, l: Limits) -> Node {
        let livre = Limits::new(Size::new(f32::INFINITY, 92.0));
        let mut nos: Vec<Node> = self.paineis.iter().enumerate().map(|(i, p)| cx.child(i * 2, &p.0, livre)).collect();
        let mut recolhidos = vec![false; nos.len()];
        let mut largura: f32 = nos.iter().map(|n| n.size().width).sum();
        for i in (0..nos.len()).rev() {
            if largura <= l.max.width {
                break;
            }
            let no = cx.child(i * 2 + 1, &self.paineis[i].1, livre);
            let ganho = nos[i].size().width - no.size().width;
            // Painel de um botão só não ganha nada recolhido.
            if ganho > 0.0 {
                largura -= ganho;
                nos[i] = no;
                recolhidos[i] = true;
            }
        }
        let mut x = 0.0;
        for n in &mut nos {
            n.place(Point::new(x, 0.0));
            x += n.size().width;
        }
        *self.recolhidos.borrow_mut() = recolhidos;
        Node { rect: Rect::new(Point::ORIGIN, Size::new(l.max.width, 92.0)), key: cx.key(), children: nos, ..Default::default() }
    }
    fn draw(&self, n: &Node, cx: &mut DrawCx) {
        for (w, no) in self.a_vista().into_iter().zip(&n.children) {
            w.draw(no, cx);
        }
    }
    fn event(&self, n: &Node, ev: &Event, cx: &mut EventCx<M>) -> Captured {
        // Só aqui a posição já é a da janela: no layout ainda é relativa.
        *self.lugares.borrow_mut() = n.children.iter().map(|n| n.rect).collect();
        if self.a_vista().into_iter().zip(&n.children).any(|(w, no)| w.event(no, ev, cx) == Captured::Yes) { Captured::Yes } else { Captured::No }
    }
}

/// O painel recolhido `i`, aberto por cima do desenho e embaixo do botão dele. Clicar fora fecha.
pub fn painel_aberto<'a, M: Clone + 'a>(aba: usize, i: usize, ferramenta: &str, lugares: &Lugares, janela: Size, f: impl Fn(Pedido) -> M, widget: impl Fn(&'static str) -> Element<'a, M>) -> Option<Element<'a, M>> {
    let p = ABAS.get(aba)?.paineis.get(i)?;
    let lugar = *lugares.borrow().get(i)?;
    let caixa = container(container(painel_view(p, ferramenta, &f, &widget)).height(92))
        .style(|_| Style::default().background(COR_PAINEL_FAIXA()).border(Border::rounded(6.0).color(COR_BORDA(), 1.0)));
    // Na metade direita alinha pela direita do botão, para não sair da janela.
    let direita = lugar.x + lugar.width / 2.0 > janela.width / 2.0;
    let (left, right) = if direita { (0.0, (janela.width - lugar.x - lugar.width).max(0.0)) } else { (lugar.x, 0.0) };
    let solto = container(opaque(caixa)).width(Length::FILL).align_x(if direita { Align::End } else { Align::Start }).padding(Padding { top: lugar.y + lugar.height, left, right, bottom: 0.0 });
    let fundo = mouse_area(Space::new(Length::FILL, Length::FILL)).on_press(f(Pedido::Painel(None)));
    Some(stack([fundo.into(), solto.into()]).width(Length::FILL).height(Length::FILL).into())
}

/// As abas e os painéis da aba escolhida. `ferramenta` = o comando em andamento (o botão dele fica aceso); `widget`
/// fabrica os controles que não são botão (camada atual, cor…).
pub fn faixa<'a, M: Clone + 'a>(aba: usize, ferramenta: &str, lugares: &'a Lugares, f: impl Fn(Pedido) -> M, widget: impl Fn(&'static str) -> Element<'a, M>) -> Element<'a, M> {
    let abas = row(ABAS.iter().enumerate().map(|(i, a)| {
        button(text(t(&format!("ribbon.abas.{}", a.id))).size(12)).padding([5u16, 12]).style(estilo_aba_faixa(i == aba)).on_press(f(Pedido::Aba(i))).into()
    }))
    .spacing(2);
    let aba_dados = ABAS.get(aba);
    let paineis: Element<'a, M> = match aba_dados.map(|a| a.paineis) {
        Some(ps) if !ps.is_empty() => {
            let paineis = ps.iter().enumerate().map(|(i, p)| (row![painel_view(p, ferramenta, &f, &widget), vertical_rule(1.0).color(COR_BORDA())].into(), painel_recolhido(p, i, ferramenta, &f))).collect();
            Element::new(Encaixe { paineis, recolhidos: RefCell::default(), lugares })
        }
        _ => container(text(t("ribbon.embreve")).size(12).color(COR_TEXTO_MUTED())).padding(12).height(92).into(),
    };
    column![
        container(abas).padding([2u16, 8]),
        container(paineis).width(Length::FILL).style(|_| Style::default().background(COR_PAINEL_FAIXA())),
    ]
    .into()
}

#[cfg(test)]
mod testes {
    #[test]
    fn todo_comando_da_faixa_existe_no_motor_e_tem_texto() {
        for aba in super::ABAS {
            assert_ne!(crate::idioma::t(&format!("ribbon.abas.{}", aba.id)), format!("ribbon.abas.{}", aba.id));
            for p in aba.paineis {
                for b in p.botoes {
                    if let Some(c) = b.comando {
                        assert!(feathercad_core::comandos::CONHECIDOS.contains(&c), "o motor não tem `{c}`");
                    }
                    if b.widget.is_none() {
                        let chave = format!("ribbon.botoes.{}.rotulo", b.id);
                        assert_ne!(crate::idioma::t(&chave), chave, "falta o texto de `{}`", b.id);
                    }
                }
            }
        }
    }

    #[test]
    fn a_modelagem_3d_so_mostra_o_que_funciona() {
        let mut m = crate::motor::Motor::default();
        m.estado_de("documento_novo", serde_json::json!({ "unidade": "mm" })).unwrap();
        let aba = super::ABAS.iter().find(|a| a.id == "modelo3d").unwrap();
        for c in aba.paineis.iter().flat_map(|p| p.botoes).filter_map(|b| b.comando) {
            let e = m.estado_de("executar", serde_json::json!({ "comando": c })).unwrap();
            assert_eq!(e.ferramenta, c, "o botão abre outra ferramenta");
            for texto in ["0;0", "10;10", "10;20"] {
                m.estado_de("digitar", serde_json::json!({ "texto": texto })).unwrap();
            }
            assert!(!m.ponte.documento_mut().entidades().is_empty(), "`{c}` não desenhou nada");
        }
        let util = |b: &super::Botao| b.comando.is_some() || b.acao.is_some() || b.widget.is_some();
        assert!(super::ABAS.iter().all(|a| a.paineis.iter().flat_map(|p| p.botoes).any(util)), "aba só com botão morto");
    }
}
