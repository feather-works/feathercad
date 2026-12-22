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

/// O layout pronto para pintar.
pub struct NaTela {
    pub ver: Ver,
    prontas: HashMap<u64, Pronta>,
    /// A viewport em que se entrou.
    aberta: Option<u64>,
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
        let mut antes = self.papel.na_tela.take().map(|n| n.prontas).unwrap_or_default();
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
        self.papel.na_tela = Some(NaTela { ver, prontas, aberta: self.estado.viewport_aberta });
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
                p.cena.pintar_com_imagens(r, Rect { x: moldura.x - d.x, y: moldura.y - d.y, ..moldura }, imagens);
                r.pop_transform();
                r.pop_clip();
            }
            if let Some(p) = Path::rect(moldura) {
                // A viewport em que se entrou tem a moldura grossa, como no AutoCAD.
                let (cor, largura) = if self.aberta == Some(v.id) { ("#14746f", 3.0) } else { ("#9aa3ad", 1.0) };
                r.stroke_path(&p, &Stroke::new(largura), Color::hex(cor).unwrap_or(Color::BLACK));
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
