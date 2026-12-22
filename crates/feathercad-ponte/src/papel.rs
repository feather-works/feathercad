//! O espaço do papel na ponte: o que o layout mostra, o quadro de cada viewport e as edições de layout e viewport.

use feathercad_core::documento::{Espaco, Id, Unidade};
use feathercad_core::folha::texto_da_escala;
use feathercad_core::geom::Ponto;
use feathercad_core::papel::{AjusteDeLayout, AjusteDeViewport, Caixa};
use feathercad_core::quadro;
use feathercad_core::vista::Vista;
use serde::{Deserialize, Serialize};

use crate::{json, ler, PedidoMouse, PedidoVista, Ponte};

#[derive(Deserialize)]
struct PedidoAba {
    nome: String,
}

#[derive(Deserialize)]
struct PedidoQuadroViewport {
    vista: Vista,
    id: Id,
    /// O pedaço da tela a desenhar (x, y, largura, altura, em pixels).
    area: [f64; 4],
}

/// Uma edição de layout ou viewport.
#[derive(Deserialize)]
#[serde(tag = "acao", rename_all = "snake_case")]
enum Acao {
    LayoutNovo { nome: String, papel: String, em_pe: bool },
    LayoutConfigurar { de: String, nome: String, papel: String, em_pe: bool, viewport: Option<PedidoViewport> },
    LayoutApagar { nome: String },
    /// Entra na viewport `id`; sem ele, volta à folha.
    ViewportEntrar { id: Option<Id> },
    ViewportNova,
    /// A moldura nova: canto de baixo à esquerda e canto de cima à direita, em mm.
    ViewportMoldura { id: Id, min: (f64, f64), max: (f64, f64) },
    ViewportApagar { id: Id },
}

#[derive(Deserialize)]
struct PedidoViewport {
    id: Id,
    escala: Option<f64>,
    bloqueada: bool,
}

#[derive(Deserialize)]
struct PedidoNavegar {
    vista: Vista,
    x: f64,
    y: f64,
    #[serde(default)]
    dx: f64,
    #[serde(default)]
    dy: f64,
    #[serde(default = "um")]
    fator: f64,
}

fn um() -> f64 {
    1.0
}

/// O layout na tela, em pixels: `[x, y, largura, altura]`.
#[derive(Serialize)]
struct Papel {
    folha: [f64; 4],
    viewports: Vec<ViewportNaTela>,
}

#[derive(Serialize)]
struct ViewportNaTela {
    id: Id,
    moldura: [f64; 4],
    escala_texto: String,
    automatica: bool,
    bloqueada: bool,
    /// Pixels por unidade do Modelo e o pixel em que cai a origem dele: com a mesma escala e a mesma `versao`, o quadro
    /// já montado vale, transladado.
    escala: f64,
    origem: (f64, f64),
    versao: u64,
}

fn na_tela((min, max): Caixa, v: &Vista) -> [f64; 4] {
    let ((x0, y1), (x1, y0)) = (v.para_tela(min), v.para_tela(max));
    [x0, y0, x1 - x0, y1 - y0]
}

impl Ponte {
    /// O pedido do mouse com a vista em que ele age (dentro de uma viewport, a do Modelo por ela).
    pub(crate) fn mouse(&self, comando: &str, corpo: &[u8]) -> Result<PedidoMouse, String> {
        let mut m: PedidoMouse = ler(comando, corpo)?;
        m.vista = self.doc.vista_de_trabalho(&m.vista);
        Ok(m)
    }

    /// No papel tudo é em milímetros, qualquer que seja a unidade do desenho.
    pub(crate) fn unidade_de_trabalho(&self) -> Option<Unidade> {
        match self.doc.espaco_ativo() {
            Espaco::Layout(_) => Some(Unidade::Milimetro),
            Espaco::Modelo => self.doc.unidade(),
        }
    }

    /// O que está em andamento e a seleção são do espaço de onde se sai.
    fn largar_o_que_estava_fazendo(&mut self) {
        self.sessao.cancelar(&mut self.doc);
        self.sessao.cancelar(&mut self.doc);
        self.sessao.limpar_selecao();
    }

    pub(crate) fn layout_alternar(&mut self, corpo: &[u8]) -> Result<Vec<u8>, String> {
        let p: PedidoAba = ler("layout_alternar", corpo)?;
        self.largar_o_que_estava_fazendo();
        let modelo = ["modelo", "model"].iter().any(|m| p.nome.eq_ignore_ascii_case(m));
        if !self.doc.abrir_aba((!modelo).then_some(p.nome.as_str())) {
            return Err(format!("não existe o layout `{}`", p.nome));
        }
        self.estado()
    }

    /// `null` na aba Modelo.
    pub(crate) fn papel_ver(&self, corpo: &[u8]) -> Result<Vec<u8>, String> {
        let p: PedidoVista = ler("papel_ver", corpo)?;
        let Some(l) = self.doc.layout_da_aba() else { return json(&None::<Papel>) };
        // A seleção só pinta o Modelo quando é dele.
        let selecao = if *self.doc.espaco_ativo() == Espaco::Modelo { (self.sessao.revisao_da_selecao() << 32) + (u64::from(self.sessao.arrastando()) << 62) } else { 0 };
        let viewports = l.viewports.iter().map(|v| {
            let vista = self.doc.vista_da_viewport(v, &p.vista);
            ViewportNaTela {
                id: v.id,
                moldura: na_tela(v.caixa(), &p.vista),
                escala_texto: texto_da_escala(self.doc.enquadramento(v).1),
                automatica: v.automatica(),
                bloqueada: v.bloqueada,
                escala: vista.escala,
                origem: vista.para_tela(Ponto::novo(0.0, 0.0)),
                versao: self.doc.versao_do_modelo() + selecao,
            }
        });
        json(&Papel { folha: na_tela(l.caixa(), &p.vista), viewports: viewports.collect() })
    }

    /// O Modelo como a viewport o mostra, só no pedaço pedido da tela (o corte exato na moldura é de quem pinta).
    pub(crate) fn quadro_viewport(&self, corpo: &[u8]) -> Result<Vec<u8>, String> {
        let p: PedidoQuadroViewport = ler("quadro_viewport", corpo)?;
        let v = self.doc.layout_da_aba().and_then(|l| l.viewports.iter().find(|v| v.id == p.id)).ok_or("a viewport não existe mais")?;
        let vista = self.doc.vista_da_viewport(v, &p.vista);
        let [x, y, w, h] = p.area;
        let area = (vista.para_mundo(x, y + h), vista.para_mundo(x + w, y));
        Ok(quadro::montar_viewport(&self.doc, &vista, area, true, self.sessao.selecao(), self.sessao.arrastando()))
    }

    pub(crate) fn papel_acao(&mut self, corpo: &[u8]) -> Result<Vec<u8>, String> {
        match ler("papel_acao", corpo)? {
            Acao::LayoutNovo { nome, papel, em_pe } => self.doc.layout_novo(&nome, &papel, em_pe)?,
            Acao::LayoutConfigurar { de, nome, papel, em_pe, viewport } => {
                let viewport = viewport.map(|v| AjusteDeViewport { id: v.id, escala: v.escala, bloqueada: v.bloqueada });
                self.doc.layout_configurar(&de, &AjusteDeLayout { nome, papel, em_pe, viewport })?;
            }
            Acao::LayoutApagar { nome } => {
                self.largar_o_que_estava_fazendo();
                self.doc.layout_apagar(&nome)?;
            }
            Acao::ViewportEntrar { id } => self.entrar_na_viewport(id),
            Acao::ViewportNova => {
                self.entrar_na_viewport(None);
                self.doc.viewport_nova()?;
            }
            Acao::ViewportMoldura { id, min, max } => self.doc.viewport_moldura(id, (Ponto::novo(min.0, min.1), Ponto::novo(max.0, max.1)))?,
            Acao::ViewportApagar { id } => {
                self.largar_o_que_estava_fazendo();
                self.doc.viewport_apagar(id)?;
            }
        }
        self.estado()
    }

    fn entrar_na_viewport(&mut self, id: Option<Id>) {
        self.largar_o_que_estava_fazendo();
        self.doc.viewport_entrar(id);
    }

    /// Duplo clique num layout: dentro de uma viewport entra nela, fora volta à folha. `null` = não muda nada.
    pub(crate) fn viewport_duplo_clique(&mut self, corpo: &[u8]) -> Result<Vec<u8>, String> {
        let p: PedidoNavegar = ler("viewport_duplo_clique", corpo)?;
        let id = self.doc.viewport_em(p.vista.para_mundo(p.x, p.y));
        if self.doc.aba().is_none() || id == self.doc.viewport_aberta().map(|v| v.id) {
            return json(&None::<()>);
        }
        self.entrar_na_viewport(id);
        self.estado()
    }

    /// Anda ou aproxima o Modelo dentro da viewport. `null` = quem anda é a folha.
    pub(crate) fn viewport_navegar(&mut self, corpo: &[u8]) -> Result<Vec<u8>, String> {
        let p: PedidoNavegar = ler("viewport_navegar", corpo)?;
        if !self.doc.viewport_navegar(&p.vista, (p.x, p.y), (p.dx, p.dy), p.fator) {
            return json(&None::<()>);
        }
        self.estado()
    }
}
