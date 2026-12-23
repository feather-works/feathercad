//! O layout na tela: a folha, as viewports e o que cada uma mostra. As contas são do motor (`papel_ver`,
//! `quadro_viewport`); aqui fica o quadro já montado de cada viewport, que se translada enquanto a escala e o desenho
//! são os mesmos em vez de refazer o Modelo a cada movimento da vista.

use std::collections::HashMap;

use feathercad_core::vista::Vista;
use pelicano::{Border, Color, Path, Point, Rect, Renderer, Shadow, Stroke, Transform};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::area::{Cena, Imagens};
use crate::doc::Doc;
use crate::quadro::{self, Imagem};

/// O que o motor diz do layout na tela (pixels).
#[derive(Debug, Clone, Deserialize)]
pub struct Ver {
    folha: [f32; 4],
    pub viewports: Vec<Viewport>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Viewport {
    pub id: u64,
    moldura: [f32; 4],
    escala: f64,
    origem: (f64, f64),
    versao: u64,
    pub escala_texto: String,
}

/// O Modelo já montado para uma viewport.
struct Pronta {
    cena: Cena,
    /// O pedaço da tela que a cena cobre, onde caía a origem do Modelo, a escala e a versão, na hora de montar.
    area: Rect,
    origem: (f64, f64),
    escala: f64,
    versao: u64,
}

impl Pronta {
    /// Quanto o Modelo andou na tela desde então.
    fn desvio(&self, v: &Viewport) -> Point {
        Point::new((v.origem.0 - self.origem.0) as f32, (v.origem.1 - self.origem.1) as f32)
    }

    /// Ainda serve para mostrar `visivel`?
    fn serve(&self, v: &Viewport, visivel: Rect) -> bool {
        // A escala é recalculada a cada pedido: compara com folga de arredondamento.
        let mesma = self.versao == v.versao && (self.escala / v.escala - 1.0).abs() < 1e-9;
        let d = self.desvio(v);
        let (x, y) = (visivel.x - d.x, visivel.y - d.y);
        mesma && x >= self.area.x - 0.5 && y >= self.area.y - 0.5 && x + visivel.width <= self.area.x + self.area.width + 0.5 && y + visivel.height <= self.area.y + self.area.height + 0.5
    }
}

/// Quão perto da borda, em pixels, o mouse pega a moldura; e o canto, que tem um quadradinho.
const ALCANCE_DA_BORDA: f32 = 5.0;
const ALCANCE_DO_CANTO: f32 = 8.0;
const COR_DA_ESCOLHIDA: &str = "#14746f";

/// A moldura na mão do mouse. `canto`: qual ele puxa (direita?, baixo?); sem ele, move a moldura toda.
#[derive(Debug, Clone, Copy)]
struct Arrasto {
    id: u64,
    inicio: Point,
    canto: Option<(bool, bool)>,
    antes: Rect,
    agora: Rect,
}

impl Arrasto {
    fn levar(&mut self, p: Point) {
        let (dx, dy, a) = (p.x - self.inicio.x, p.y - self.inicio.y, self.antes);
        self.agora = match self.canto {
            None => Rect { x: a.x + dx, y: a.y + dy, ..a },
            Some((direita, baixo)) => {
                // O canto oposto fica; passar por cima dele vira a moldura do avesso, e continua valendo.
                let (fixo_x, movel_x) = if direita { (a.x, a.x + a.width + dx) } else { (a.x + a.width, a.x + dx) };
                let (fixo_y, movel_y) = if baixo { (a.y, a.y + a.height + dy) } else { (a.y + a.height, a.y + dy) };
                Rect { x: fixo_x.min(movel_x), y: fixo_y.min(movel_y), width: (fixo_x - movel_x).abs(), height: (fixo_y - movel_y).abs() }
            }
        };
    }
}

/// Os cantos de uma moldura, com o lado de cada um (direita?, baixo?).
fn cantos(q: Rect) -> [((bool, bool), Point); 4] {
    [(false, false), (true, false), (true, true), (false, true)].map(|(d, b)| ((d, b), Point::new(q.x + if d { q.width } else { 0.0 }, q.y + if b { q.height } else { 0.0 })))
}

/// O layout pronto para pintar.
pub struct NaTela {
    pub ver: Ver,
    prontas: HashMap<u64, Pronta>,
    /// A viewport em que se entrou.
    aberta: Option<u64>,
    /// A moldura em que se clicou: mostra os cantos, e o Delete a apaga.
    pub escolhida: Option<u64>,
    arrasto: Option<Arrasto>,
}

/// O que a aba guarda do espaço do papel.
#[derive(Default)]
pub struct Papel {
    pub na_tela: Option<NaTela>,
    /// Por onde se olhava o Modelo antes de ir para um layout: voltar não perde o lugar.
    vista_do_modelo: Option<Vista>,
}

impl Papel {
    /// A escala da viewport em que se entrou, ou a da única do layout.
    pub fn escala_texto(&self, aberta: Option<u64>) -> Option<String> {
        let vs = &self.na_tela.as_ref()?.ver.viewports;
        let v = match aberta {
            Some(id) => vs.iter().find(|v| v.id == id),
            None => vs.first().filter(|_| vs.len() == 1),
        };
        v.map(|v| v.escala_texto.clone())
    }

    pub fn imagens(&self) -> impl Iterator<Item = &Imagem> {
        self.na_tela.iter().flat_map(|n| n.prontas.values()).flat_map(|p| p.cena.imagens.iter())
    }
}

fn rect([x, y, width, height]: [f32; 4]) -> Rect {
    Rect { x, y, width, height }
}

impl Doc {
    /// A aba mudou (pelo clique, ou desfazendo a criação do layout que estava na tela): o papel aparece inteiro, e o
    /// Modelo volta por onde se olhava.
    pub fn aba_mudou(&mut self, antes: Option<String>) {
        let vista = self.vista;
        self.papel.na_tela = None; // a moldura escolhida era da outra folha
        if antes.is_none() {
            self.papel.vista_do_modelo = Some(vista);
        }
        match self.papel.vista_do_modelo.filter(|_| self.estado.aba.is_none()) {
            // O tamanho da janela pode ter mudado enquanto isso.
            Some(v) => self.vista_mudou(Ok(Vista { largura: vista.largura, altura: vista.altura, ..v })),
            None => {
                (self.vista.rotacao_x, self.vista.rotacao_z) = (0.0, 0.0);
                self.ajustar();
            }
        }
    }

    /// Põe em dia a folha e as viewports; só refaz o Modelo nas que a cena guardada não cobre mais.
    pub fn redesenhar_papel(&mut self) {
        if self.estado.aba.is_none() {
            self.papel.na_tela = None;
            return;
        }
        let ver = match self.motor.json::<Option<Ver>>("papel_ver", json!({ "vista": self.vista })) {
            Ok(Some(v)) => v,
            Ok(None) => return self.papel.na_tela = None,
            Err(e) => return self.erro = Some(e),
        };
        let (mut antes, escolhida, arrasto) = self.papel.na_tela.take().map(|n| (n.prontas, n.escolhida, n.arrasto)).unwrap_or_default();
        let escolhida = escolhida.filter(|id| self.estado.viewport_aberta.is_none() && ver.viewports.iter().any(|v| v.id == *id));
        let tela = Rect { x: 0.0, y: 0.0, width: self.vista.largura as f32, height: self.vista.altura as f32 };
        let mut prontas = HashMap::new();
        for v in &ver.viewports {
            let visivel = tela.intersect(&rect(v.moldura));
            if visivel.width <= 0.0 || visivel.height <= 0.0 {
                continue;
            }
            if let Some(p) = antes.remove(&v.id).filter(|p| p.serve(v, visivel)) {
                prontas.insert(v.id, p);
                continue;
            }
            // Com folga de meia largura para cada lado: andar um pouco com a vista não refaz.
            let area = Rect { x: visivel.x - visivel.width / 2.0, y: visivel.y - visivel.height / 2.0, width: visivel.width * 2.0, height: visivel.height * 2.0 };
            let pedido: Value = json!({ "vista": self.vista, "id": v.id, "area": [area.x, area.y, area.width, area.height] });
            match self.motor.ponte.chamar("quadro_viewport", pedido.to_string().as_bytes()).and_then(|b| quadro::ler(&b)) {
                Ok(Some(q)) => {
                    let cena = Cena::nova(q, "nada", self.tamanho(), &self.vista);
                    prontas.insert(v.id, Pronta { cena, area, origem: v.origem, escala: v.escala, versao: v.versao });
                }
                Ok(None) => {}
                Err(e) => self.erro = Some(e),
            }
        }
        self.papel.na_tela = Some(NaTela { ver, prontas, aberta: self.estado.viewport_aberta, escolhida, arrasto: arrasto.filter(|_| escolhida.is_some()) });
    }

    /// Clique na folha: na borda de uma moldura escolhe e começa a puxar (`true`); fora, deixa a que estava escolhida.
    pub fn moldura_pegar(&mut self, p: Point) -> bool {
        let Some(n) = self.papel.na_tela.as_mut().filter(|n| n.aberta.is_none()) else { return false };
        let achada = n.ver.viewports.iter().rev().find_map(|v| {
            let q = rect(v.moldura);
            let canto = cantos(q).into_iter().find(|(_, c)| n.escolhida == Some(v.id) && (p.x - c.x).abs() <= ALCANCE_DO_CANTO && (p.y - c.y).abs() <= ALCANCE_DO_CANTO).map(|(lado, _)| lado);
            let dentro = |folga: f32| p.x >= q.x - folga && p.x <= q.x + q.width + folga && p.y >= q.y - folga && p.y <= q.y + q.height + folga;
            (canto.is_some() || dentro(ALCANCE_DA_BORDA) && !dentro(-ALCANCE_DA_BORDA)).then_some(Arrasto { id: v.id, inicio: p, canto, antes: q, agora: q })
        });
        n.escolhida = achada.map(|a| a.id);
        n.arrasto = achada;
        achada.is_some()
    }

    /// O mouse andou com a moldura na mão: só ela se mexe na tela, até soltar.
    pub fn moldura_levar(&mut self, p: Point) -> bool {
        let a = self.papel.na_tela.as_mut().and_then(|n| n.arrasto.as_mut());
        a.map(|a| a.levar(p)).is_some()
    }

    /// Soltou: a moldura fica onde está (`andou` = `false`: foi só um clique, para escolher).
    pub fn moldura_soltar(&mut self, limiar: f32) -> bool {
        let Some(a) = self.papel.na_tela.as_mut().and_then(|n| n.arrasto.take()) else { return false };
        let d = (a.agora.x - a.antes.x).abs().max((a.agora.y - a.antes.y).abs()).max((a.agora.width - a.antes.width).abs()).max((a.agora.height - a.antes.height).abs());
        if d >= limiar {
            let mm = |x: f32, y: f32| self.vista.para_mundo(f64::from(x), f64::from(y));
            let (min, max) = (mm(a.agora.x, a.agora.y + a.agora.height), mm(a.agora.x + a.agora.width, a.agora.y));
            self.pedir("papel_acao", json!({ "acao": "viewport_moldura", "id": a.id, "min": [min.x, min.y], "max": [max.x, max.y] }));
        }
        true
    }

    /// Larga a moldura (Esc). `true` se havia uma escolhida.
    pub fn moldura_largar(&mut self) -> bool {
        self.papel.na_tela.as_mut().is_some_and(|n| {
            n.arrasto = None;
            n.escolhida.take().is_some()
        })
    }

    pub fn moldura_escolhida(&self) -> Option<u64> {
        self.papel.na_tela.as_ref()?.escolhida
    }

    /// Apaga a moldura escolhida. `false` se não há.
    pub fn moldura_apagar(&mut self) -> bool {
        let Some(id) = self.moldura_escolhida() else { return false };
        self.pedir("papel_acao", json!({ "acao": "viewport_apagar", "id": id }));
        true
    }

    /// Uma moldura nova, já escolhida para levar ao lugar.
    pub fn moldura_nova(&mut self) {
        self.pedir("papel_acao", json!({ "acao": "viewport_nova" }));
        if let Some(n) = &mut self.papel.na_tela {
            n.escolhida = n.ver.viewports.last().map(|v| v.id);
        }
    }
}

impl NaTela {
    /// A folha e as viewports. Vem com a origem já transladada para o canto da área `b`.
    pub fn pintar(&self, r: &mut Renderer, b: Rect, imagens: &Imagens) {
        let na_janela = |q: Rect| Rect { x: q.x + b.x, y: q.y + b.y, ..q };
        r.push_clip(b, [0.0; 4]);
        let sombra = Shadow { color: Color::BLACK.alpha(0.35), offset: Point::new(3.0, 4.0), blur: 8.0 };
        r.fill_quad(na_janela(rect(self.ver.folha)), Some(&pelicano::Background::Color(Color::WHITE)), Border::default(), Some(sombra));
        for v in &self.ver.viewports {
            let moldura = rect(v.moldura);
            if let Some(p) = self.prontas.get(&v.id) {
                let d = p.desvio(v);
                r.push_clip(na_janela(moldura), [0.0; 4]);
                r.push_transform(Transform::translate(d.x, d.y));
                p.cena.pintar(r, Rect { x: moldura.x - d.x, y: moldura.y - d.y, ..moldura }, Color::WHITE, imagens);
                r.pop_transform();
                r.pop_clip();
            }
            if let Some(p) = Path::rect(moldura) {
                // A viewport em que se entrou tem a moldura grossa, como no AutoCAD.
                let (cor, largura) = if self.aberta == Some(v.id) { (COR_DA_ESCOLHIDA, 3.0) } else { ("#9aa3ad", 1.0) };
                r.stroke_path(&p, &Stroke::new(largura), Color::hex(cor).unwrap_or(Color::BLACK));
            }
        }
        // Por cima de todas, a escolhida: onde o mouse a está levando, com os cantos de puxar.
        if let Some(v) = self.ver.viewports.iter().find(|v| self.escolhida == Some(v.id)) {
            let q = self.arrasto.map_or(rect(v.moldura), |a| a.agora);
            let cor = Color::hex(COR_DA_ESCOLHIDA).unwrap_or(Color::BLACK);
            if let Some(p) = Path::rect(q) {
                r.stroke_path(&p, &Stroke::new(2.0), cor);
            }
            for (_, c) in cantos(q) {
                if let Some(p) = Path::rect(Rect { x: c.x - 5.0, y: c.y - 5.0, width: 10.0, height: 10.0 }) {
                    r.fill_path(&p, cor, pelicano::FillRule::NonZero);
                }
            }
        }
        r.pop_clip();
    }
}

#[cfg(test)]
pub mod testes {
    use super::*;
    use crate::area::EventoArea;
    use pelicano::MouseButton;

    /// 10 m de linha num desenho em metros, no `Layout 1` (A4 deitado, uma viewport automática: 1:50).
    pub fn no_layout() -> Doc {
        let mut d = Doc::novo(crate::idioma::para_o_motor(&Default::default()), &crate::config::Config::default(), "x".into(), false);
        d.pedir("documento_novo", json!({ "unidade": "m" }));
        d.pedir("linha_criar", json!({ "a": { "x": 0, "y": 0 }, "b": { "x": 10, "y": 0 } }));
        d.pedir("layout_alternar", json!({ "nome": "Layout 1" }));
        d
    }

    /// A linha do Modelo como a viewport `id` a pinta agora: x inicial e final, na tela.
    fn linha(d: &Doc, id: u64) -> (f32, f32) {
        let n = d.papel.na_tela.as_ref().unwrap();
        let v = n.ver.viewports.iter().find(|v| v.id == id).unwrap();
        let p = &n.prontas[&id];
        let b = p.cena.caixa_dos_tracos().unwrap();
        (b.x + p.desvio(v).x, b.x + b.width + p.desvio(v).x)
    }

    #[test]
    fn a_viewport_mostra_o_modelo_na_escala_do_papel_e_andar_com_a_vista_nao_o_refaz() {
        let mut d = no_layout();
        let px_por_mm = d.vista.escala as f32;
        let (a, b) = linha(&d, 1);
        assert!((b - a - 200.0 * px_por_mm).abs() < 0.1, "10 m a 1:50 = 200 mm de papel");
        let origem = d.papel.na_tela.as_ref().unwrap().prontas[&1].origem;
        let p = Point::new(400.0, 300.0);
        d.area(EventoArea::Apertar(MouseButton::Middle, p, p, false));
        d.area(EventoArea::Mover(Point::new(430.0, 310.0)));
        d.area(EventoArea::Soltar(MouseButton::Middle, Point::new(430.0, 310.0)));
        assert_eq!(d.papel.na_tela.as_ref().unwrap().prontas[&1].origem, origem, "a mesma cena, transladada");
        assert!((linha(&d, 1).0 - a - 30.0).abs() < 0.01);
        d.zoom_no_centro(2.0);
        let (c, e) = linha(&d, 1);
        assert!((e - c - 400.0 * px_por_mm).abs() < 0.1, "outra escala, outra cena");
        // Um objeto novo no Modelo aparece.
        d.pedir("linha_criar", json!({ "a": { "x": 0, "y": 0 }, "b": { "x": 10, "y": 0 } }));
        assert_ne!(d.papel.na_tela.as_ref().unwrap().prontas[&1].origem, origem);
    }

    #[test]
    fn voltar_ao_modelo_volta_ao_lugar_e_desfazer_o_layout_da_tela_nao_deixa_a_aba_orfa() {
        let mut d = no_layout();
        d.pedir("layout_alternar", json!({ "nome": "modelo" }));
        d.zoom_no_centro(3.0);
        let v = d.vista;
        d.pedir("papel_acao", json!({ "acao": "layout_novo", "nome": "Prancha", "papel": "A3", "em_pe": true }));
        d.pedir("layout_alternar", json!({ "nome": "Prancha" }));
        assert_ne!(d.vista, v);
        d.pedir("desfazer", Value::Null);
        assert_eq!((d.estado.aba.as_deref(), d.vista), (None, v));
        assert!(d.papel.na_tela.is_none() && d.estado.layouts.len() == 2);
    }
}
