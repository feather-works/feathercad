//! Snap ao objeto (OSNAP): os pontos notáveis onde o cursor pode grudar e quais tipos estão ligados.
//!
//! Cada entidade é decomposta em **primitivas** (segmento reto ou arco/círculo; o bulge da polilinha vira arco
//! exato). Dos candidatos dentro do alcance ganha o mais perto do cursor; o "Mais próximo" só vale quando
//! nenhum outro tipo achou nada. Perpendicular e Tangente pedem o ponto anterior (`base`).

use crate::documento::{Documento, Entidade, Geometria};
use crate::geom::{normalizar_graus, Ponto, Vertice};

/// O tipo de um ponto de snap. A ordem é a de desempate (mais à frente perde o empate).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TipoSnap {
    Extremidade,
    Intersecao,
    Meio,
    Centro,
    Quadrante,
    No,
    Perpendicular,
    Tangente,
    Proximo,
}

impl TipoSnap {
    pub const TODOS: [TipoSnap; 9] = [Self::Extremidade, Self::Intersecao, Self::Meio, Self::Centro, Self::Quadrante, Self::No, Self::Perpendicular, Self::Tangente, Self::Proximo];

    /// O nome que trafega na ponte e nos arquivos de preferência.
    pub fn nome(self) -> &'static str {
        match self {
            Self::Extremidade => "extremidade",
            Self::Intersecao => "intersecao",
            Self::Meio => "meio",
            Self::Centro => "centro",
            Self::Quadrante => "quadrante",
            Self::No => "no",
            Self::Perpendicular => "perpendicular",
            Self::Tangente => "tangente",
            Self::Proximo => "proximo",
        }
    }

    pub fn de_nome(nome: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|t| t.nome() == nome)
    }
}

/// Quais tipos de snap estão ligados.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModosSnap {
    ligados: [bool; 9],
}

impl Default for ModosSnap {
    /// De fábrica (como o AutoCAD): extremidade, interseção, meio, centro, quadrante, nó e perpendicular.
    fn default() -> Self {
        let mut m = Self { ligados: [false; 9] };
        for t in [TipoSnap::Extremidade, TipoSnap::Intersecao, TipoSnap::Meio, TipoSnap::Centro, TipoSnap::Quadrante, TipoSnap::No, TipoSnap::Perpendicular] {
            m.definir(t, true);
        }
        m
    }
}

impl ModosSnap {
    pub fn ligado(&self, t: TipoSnap) -> bool {
        self.ligados[t as usize]
    }

    pub fn definir(&mut self, t: TipoSnap, ligado: bool) {
        self.ligados[t as usize] = ligado;
    }
}

/// Um ponto onde o cursor pode grudar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Achado {
    pub ponto: Ponto,
    pub tipo: TipoSnap,
}

/// Uma peça simples de uma entidade.
#[derive(Clone, Copy, Debug)]
enum Prim {
    Seg(Ponto, Ponto),
    /// `varredura` em graus, anti-horária a partir de `inicio`; 360 = círculo.
    Arco { centro: Ponto, raio: f64, inicio: f64, varredura: f64 },
}

fn no_arco(inicio: f64, varredura: f64, angulo: f64) -> bool {
    varredura >= 360.0 - 1e-9 || normalizar_graus(angulo - inicio) <= varredura + 1e-9
}

fn ponto_no_arco(centro: Ponto, raio: f64, graus: f64) -> Ponto {
    Ponto::novo(centro.x + raio * graus.to_radians().cos(), centro.y + raio * graus.to_radians().sin())
}

/// O trecho `a → b` com `bulge` como primitiva.
fn prim_de_trecho(a: Ponto, b: Ponto, bulge: f64) -> Option<Prim> {
    let corda = a.distancia(b);
    if corda < f64::EPSILON {
        return None;
    }
    if bulge.abs() < 1e-9 || !bulge.is_finite() {
        return Some(Prim::Seg(a, b));
    }
    let (ux, uy) = ((b.x - a.x) / corda, (b.y - a.y) / corda);
    let desloc = (corda / 2.0) * (1.0 - bulge * bulge) / (2.0 * bulge);
    let centro = Ponto::novo((a.x + b.x) / 2.0 - uy * desloc, (a.y + b.y) / 2.0 + ux * desloc);
    let varredura = 4.0 * bulge.atan().to_degrees();
    let (inicio, varredura) = if varredura >= 0.0 { (centro.angulo_ate(a), varredura) } else { (centro.angulo_ate(b), -varredura) };
    Some(Prim::Arco { centro, raio: centro.distancia(a), inicio, varredura })
}

fn prims_da_polilinha(vertices: &[Vertice], fechada: bool, saida: &mut Vec<Prim>) {
    let n = vertices.len();
    let trechos = if fechada { n } else { n.saturating_sub(1) };
    for i in 0..trechos {
        if let Some(p) = prim_de_trecho(vertices[i].p, vertices[(i + 1) % n].p, vertices[i].bulge) {
            saida.push(p);
        }
    }
}

fn prims_da_entidade(g: &Geometria, saida: &mut Vec<Prim>) {
    match g {
        Geometria::Linha { a, b } => saida.push(Prim::Seg(*a, *b)),
        Geometria::Polilinha { vertices, fechada } => prims_da_polilinha(vertices, *fechada, saida),
        Geometria::Circulo { centro, raio } => saida.push(Prim::Arco { centro: *centro, raio: *raio, inicio: 0.0, varredura: 360.0 }),
        Geometria::Arco { centro, raio, inicio, fim } => saida.push(Prim::Arco { centro: *centro, raio: *raio, inicio: *inicio, varredura: crate::geom::varredura_graus(*inicio, *fim) }),
        _ => {}
    }
}

/// O ponto da primitiva mais perto de `p`.
fn mais_proximo(prim: &Prim, p: Ponto) -> Ponto {
    match *prim {
        Prim::Seg(a, b) => {
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            Ponto::novo(a.x + t * dx, a.y + t * dy)
        }
        Prim::Arco { centro, raio, inicio, varredura } => {
            let ang = centro.angulo_ate(p);
            if no_arco(inicio, varredura, ang) {
                return ponto_no_arco(centro, raio, ang);
            }
            let (a, b) = (ponto_no_arco(centro, raio, inicio), ponto_no_arco(centro, raio, inicio + varredura));
            if a.distancia(p) <= b.distancia(p) { a } else { b }
        }
    }
}

fn distancia_da_prim(prim: &Prim, p: Ponto) -> f64 {
    mais_proximo(prim, p).distancia(p)
}

// ---------------------------------------------------------------- interseções

fn seg_seg(a: Ponto, b: Ponto, c: Ponto, d: Ponto) -> Option<Ponto> {
    let (r, s) = ((b.x - a.x, b.y - a.y), (d.x - c.x, d.y - c.y));
    let den = r.0 * s.1 - r.1 * s.0;
    if den.abs() < 1e-12 {
        return None;
    }
    let (qp0, qp1) = (c.x - a.x, c.y - a.y);
    let t = (qp0 * s.1 - qp1 * s.0) / den;
    let u = (qp0 * r.1 - qp1 * r.0) / den;
    let f = -1e-9..=1.0 + 1e-9;
    (f.contains(&t) && f.contains(&u)).then(|| Ponto::novo(a.x + t * r.0, a.y + t * r.1))
}

fn seg_circulo(a: Ponto, b: Ponto, centro: Ponto, raio: f64) -> Vec<Ponto> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let (fx, fy) = (a.x - centro.x, a.y - centro.y);
    let (qa, qb, qc) = (dx * dx + dy * dy, 2.0 * (fx * dx + fy * dy), fx * fx + fy * fy - raio * raio);
    let disc = qb * qb - 4.0 * qa * qc;
    if qa < 1e-18 || disc < 0.0 {
        return Vec::new();
    }
    let raiz = disc.sqrt();
    [(-qb - raiz) / (2.0 * qa), (-qb + raiz) / (2.0 * qa)].into_iter().filter(|t| (-1e-9..=1.0 + 1e-9).contains(t)).map(|t| Ponto::novo(a.x + t * dx, a.y + t * dy)).collect()
}

fn circulo_circulo(c1: Ponto, r1: f64, c2: Ponto, r2: f64) -> Vec<Ponto> {
    let d = c1.distancia(c2);
    if d < 1e-12 || d > r1 + r2 || d < (r1 - r2).abs() {
        return Vec::new();
    }
    let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
    let h = (r1 * r1 - a * a).max(0.0).sqrt();
    let (ux, uy) = ((c2.x - c1.x) / d, (c2.y - c1.y) / d);
    let m = Ponto::novo(c1.x + a * ux, c1.y + a * uy);
    vec![Ponto::novo(m.x - h * uy, m.y + h * ux), Ponto::novo(m.x + h * uy, m.y - h * ux)]
}

fn dentro(prim: &Prim, p: Ponto) -> bool {
    match *prim {
        Prim::Seg(..) => true,
        Prim::Arco { centro, inicio, varredura, .. } => no_arco(inicio, varredura, centro.angulo_ate(p)),
    }
}

fn intersecoes(x: &Prim, y: &Prim) -> Vec<Ponto> {
    let brutas = match (*x, *y) {
        (Prim::Seg(a, b), Prim::Seg(c, d)) => return seg_seg(a, b, c, d).into_iter().collect(),
        (Prim::Seg(a, b), Prim::Arco { centro, raio, .. }) | (Prim::Arco { centro, raio, .. }, Prim::Seg(a, b)) => seg_circulo(a, b, centro, raio),
        (Prim::Arco { centro: c1, raio: r1, .. }, Prim::Arco { centro: c2, raio: r2, .. }) => circulo_circulo(c1, r1, c2, r2),
    };
    brutas.into_iter().filter(|p| dentro(x, *p) && dentro(y, *p)).collect()
}

// ---------------------------------------------------------------- candidatos

fn achados_da_prim(prim: &Prim, modos: &ModosSnap, base: Option<Ponto>, saida: &mut Vec<Achado>) {
    let mut dar = |ponto: Ponto, tipo: TipoSnap| {
        if modos.ligado(tipo) {
            saida.push(Achado { ponto, tipo });
        }
    };
    match *prim {
        Prim::Seg(a, b) => {
            dar(a, TipoSnap::Extremidade);
            dar(b, TipoSnap::Extremidade);
            dar(Ponto::novo((a.x + b.x) / 2.0, (a.y + b.y) / 2.0), TipoSnap::Meio);
            if let Some(o) = base {
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                let len_sq = dx * dx + dy * dy;
                if len_sq > 1e-12 {
                    let t = ((o.x - a.x) * dx + (o.y - a.y) * dy) / len_sq;
                    if (-1e-6..=1.0 + 1e-6).contains(&t) {
                        let p_perp = Ponto::novo(a.x + t.clamp(0.0, 1.0) * dx, a.y + t.clamp(0.0, 1.0) * dy);
                        dar(p_perp, TipoSnap::Perpendicular);
                    }
                }
            }
        }
        Prim::Arco { centro, raio, inicio, varredura } => {
            dar(centro, TipoSnap::Centro);
            if varredura < 360.0 - 1e-9 {
                dar(ponto_no_arco(centro, raio, inicio), TipoSnap::Extremidade);
                dar(ponto_no_arco(centro, raio, inicio + varredura), TipoSnap::Extremidade);
                dar(ponto_no_arco(centro, raio, inicio + varredura / 2.0), TipoSnap::Meio);
            }
            for q in [0.0, 90.0, 180.0, 270.0] {
                if no_arco(inicio, varredura, q) {
                    dar(ponto_no_arco(centro, raio, q), TipoSnap::Quadrante);
                }
            }
            if let Some(o) = base {
                let d = centro.distancia(o);
                if d > 1e-12 {
                    let ang = centro.angulo_ate(o);
                    for a in [ang, ang + 180.0] {
                        if no_arco(inicio, varredura, a) {
                            dar(ponto_no_arco(centro, raio, a), TipoSnap::Perpendicular);
                        }
                    }
                }
                if d > raio + 1e-9 {
                    // Os dois pontos de tangência: a `acos(raio/d)` de cada lado da direção centro → base.
                    let (ang, abertura) = (centro.angulo_ate(o), (raio / d).acos().to_degrees());
                    for a in [ang + abertura, ang - abertura] {
                        if no_arco(inicio, varredura, a) {
                            dar(ponto_no_arco(centro, raio, a), TipoSnap::Tangente);
                        }
                    }
                }
            }
        }
    }
}

/// `[min x, min y, max x, max y]` de tudo em que uma entidade pode grudar o cursor.
pub(crate) type CaixaDoSnap = [f64; 4];

/// A caixa do snap de uma forma. Fora dela (mais o alcance) a entidade não dá ponto nenhum, e o cursor nem olha para ela:
/// percorrer as caixas, juntas na memória, custa uma fração de percorrer as entidades. Quem não tem snap fica com a
/// caixa vazia, que nunca contém o cursor.
pub(crate) fn caixa_do_snap(g: &Geometria) -> CaixaDoSnap {
    let mut c = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    let mut juntar = |p: Ponto, folga: f64| {
        c = [c[0].min(p.x - folga), c[1].min(p.y - folga), c[2].max(p.x + folga), c[3].max(p.y + folga)];
    };
    match g {
        Geometria::Texto { ponto, .. } | Geometria::Insercao { ponto, .. } | Geometria::Ponto { p: ponto } => juntar(*ponto, 0.0),
        _ => {
            let mut prims = Vec::new();
            prims_da_entidade(g, &mut prims);
            for p in prims {
                match p {
                    Prim::Seg(a, b) => {
                        juntar(a, 0.0);
                        juntar(b, 0.0);
                    }
                    // O círculo inteiro: o centro também gruda, mesmo longe do arco.
                    Prim::Arco { centro, raio, .. } => juntar(centro, raio),
                }
            }
        }
    }
    c
}

/// Das primitivas dentro do alcance, só as `MAX_PARA_INTERSECAO` mais perto do cursor entram na conta das
/// interseções. Todas contra todas é O(k²): num mapa denso e com zoom afastado o alcance de 10 px cobre milhares
/// de segmentos, e o `cursor_mover` chegou a 2,8–5 s (medido em 30/09/2026 com um DXF de Brasília). A interseção
/// que o usuário quer é sempre entre as peças que passam mais perto do cursor.
const MAX_PARA_INTERSECAO: usize = 48;

/// O melhor ponto de snap perto de `cursor` (dentro de `tolerancia`), ou `None`.
pub fn achar(doc: &Documento, base: Option<Ponto>, cursor: Ponto, tolerancia: f64, modos: &ModosSnap) -> Option<Achado> {
    let caixas = doc.caixas_do_snap();
    let perto = |c: &CaixaDoSnap| cursor.x >= c[0] - tolerancia && cursor.x <= c[2] + tolerancia && cursor.y >= c[1] - tolerancia && cursor.y <= c[3] + tolerancia;
    achar_entre(caixas.iter().zip(doc.entidades()).filter(|(c, e)| perto(c) && doc.visivel(e)).map(|(_, e)| e), base, cursor, tolerancia, modos)
}

/// O melhor ponto de snap entre as entidades dadas (a ordem delas desempata).
fn achar_entre<'a>(entidades: impl Iterator<Item = &'a Entidade>, base: Option<Ponto>, cursor: Ponto, tolerancia: f64, modos: &ModosSnap) -> Option<Achado> {
    let mut candidatos: Vec<(Achado, f64)> = Vec::new();
    let mut proximas: Vec<Prim> = Vec::new();
    // Um vetor só, reaproveitado: um por entidade eram 100 mil alocações a cada movimento do mouse.
    let mut prims: Vec<Prim> = Vec::new();
    for e in entidades {
        prims.clear();
        prims_da_entidade(&e.geometria, &mut prims);
        // Todo ponto de snap está SOBRE uma primitiva: só quem passa dentro do alcance do cursor importa.
        // (O centro é a exceção: fica fora da curva, e gruda também com o cursor em cima dele.)
        if modos.ligado(TipoSnap::Centro) {
            for p in &prims {
                if let Prim::Arco { centro, .. } = p {
                    let dist = centro.distancia(cursor);
                    if dist <= tolerancia {
                        candidatos.push((Achado { ponto: *centro, tipo: TipoSnap::Centro }, dist));
                    }
                }
            }
        }
        for p in &prims {
            let dist_prim = distancia_da_prim(p, cursor);
            if dist_prim <= tolerancia {
                let mut achados_temp = Vec::new();
                achados_da_prim(p, modos, base, &mut achados_temp);
                for a in achados_temp {
                    let dist_efetiva = match a.tipo {
                        TipoSnap::Perpendicular | TipoSnap::Tangente => dist_prim,
                        _ => a.ponto.distancia(cursor),
                    };
                    if dist_efetiva <= tolerancia {
                        candidatos.push((a, dist_efetiva));
                    }
                }
                proximas.push(*p);
            }
        }
        if let Geometria::Texto { ponto, .. } | Geometria::Insercao { ponto, .. } | Geometria::Ponto { p: ponto } = &e.geometria {
            if modos.ligado(TipoSnap::No) {
                let dist = ponto.distancia(cursor);
                if dist <= tolerancia {
                    candidatos.push((Achado { ponto: *ponto, tipo: TipoSnap::No }, dist));
                }
            }
        }
    }
    if modos.ligado(TipoSnap::Intersecao) {
        let mut perto: Vec<(f64, Prim)> = proximas.iter().map(|p| (distancia_da_prim(p, cursor), *p)).collect();
        if perto.len() > MAX_PARA_INTERSECAO {
            perto.select_nth_unstable_by(MAX_PARA_INTERSECAO, |a, b| a.0.total_cmp(&b.0));
            perto.truncate(MAX_PARA_INTERSECAO);
        }
        for (i, (_, x)) in perto.iter().enumerate() {
            for (_, y) in &perto[i + 1..] {
                for ponto in intersecoes(x, y) {
                    let dist = ponto.distancia(cursor);
                    if dist <= tolerancia {
                        candidatos.push((Achado { ponto, tipo: TipoSnap::Intersecao }, dist));
                    }
                }
            }
        }
    }
    let melhor = candidatos
        .into_iter()
        .min_by(|(a, dist_a), (b, dist_b)| dist_a.total_cmp(dist_b).then(a.tipo.cmp(&b.tipo)))
        .map(|(a, _)| a);

    if melhor.is_some() || !modos.ligado(TipoSnap::Proximo) {
        return melhor;
    }
    proximas
        .iter()
        .map(|p| mais_proximo(p, cursor))
        .filter(|q| q.distancia(cursor) <= tolerancia)
        .min_by(|a, b| a.distancia(cursor).total_cmp(&b.distancia(cursor)))
        .map(|ponto| Achado { ponto, tipo: TipoSnap::Proximo })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn doc_com(g: Vec<Geometria>) -> Documento {
        let mut d = Documento::default();
        for x in g {
            d.adicionar_geometria(x);
        }
        d
    }

    fn linha(a: (f64, f64), b: (f64, f64)) -> Geometria {
        Geometria::Linha { a: Ponto::novo(a.0, a.1), b: Ponto::novo(b.0, b.1) }
    }

    fn so(tipo: TipoSnap) -> ModosSnap {
        let mut m = ModosSnap::default();
        for t in TipoSnap::TODOS {
            m.definir(t, t == tipo);
        }
        m
    }

    #[test]
    fn meio_da_linha() {
        let d = doc_com(vec![linha((0.0, 0.0), (10.0, 0.0))]);
        let a = achar(&d, None, Ponto::novo(5.2, 0.3), 1.0, &so(TipoSnap::Meio)).unwrap();
        assert_eq!((a.ponto, a.tipo), (Ponto::novo(5.0, 0.0), TipoSnap::Meio));
    }

    #[test]
    fn interseccao_de_duas_linhas() {
        let d = doc_com(vec![linha((0.0, 0.0), (10.0, 10.0)), linha((0.0, 10.0), (10.0, 0.0))]);
        let a = achar(&d, None, Ponto::novo(5.3, 4.8), 1.0, &so(TipoSnap::Intersecao)).unwrap();
        assert!(a.ponto.distancia(Ponto::novo(5.0, 5.0)) < 1e-9);
    }

    #[test]
    fn interseccao_de_linha_com_circulo() {
        let d = doc_com(vec![linha((-10.0, 0.0), (10.0, 0.0)), Geometria::Circulo { centro: Ponto::novo(0.0, 0.0), raio: 5.0 }]);
        let a = achar(&d, None, Ponto::novo(5.2, 0.2), 1.0, &so(TipoSnap::Intersecao)).unwrap();
        assert!(a.ponto.distancia(Ponto::novo(5.0, 0.0)) < 1e-9);
    }

    #[test]
    fn perpendicular_pede_o_ponto_anterior() {
        let d = doc_com(vec![linha((0.0, 0.0), (10.0, 0.0))]);
        assert!(achar(&d, None, Ponto::novo(3.2, 0.2), 1.0, &so(TipoSnap::Perpendicular)).is_none());
        let a = achar(&d, Some(Ponto::novo(3.0, 8.0)), Ponto::novo(3.2, 0.2), 1.0, &so(TipoSnap::Perpendicular)).unwrap();
        assert_eq!(a.ponto, Ponto::novo(3.0, 0.0));
    }

    #[test]
    fn perpendicular_em_qualquer_ponto_da_linha() {
        let d = doc_com(vec![linha((0.0, 0.0), (10.0, 0.0))]);
        // Cursor pairando em x=8.0 (longe do pé pé=3.0, mas sobre a linha): o snap perpendicular deve achar (3, 0)
        let a = achar(&d, Some(Ponto::novo(3.0, 8.0)), Ponto::novo(8.0, 0.1), 1.0, &so(TipoSnap::Perpendicular)).unwrap();
        assert_eq!(a.ponto, Ponto::novo(3.0, 0.0));
    }

    #[test]
    fn tangente_do_ponto_ao_circulo() {
        let d = doc_com(vec![Geometria::Circulo { centro: Ponto::novo(0.0, 0.0), raio: 5.0 }]);
        // De (13, 0) a tangente toca em x = 25/13, y = ±12·5/13.
        let (x, y) = (25.0 / 13.0, 60.0 / 13.0);
        let a = achar(&d, Some(Ponto::novo(13.0, 0.0)), Ponto::novo(x + 0.1, y - 0.1), 1.0, &so(TipoSnap::Tangente)).unwrap();
        assert!(a.ponto.distancia(Ponto::novo(x, y)) < 1e-9);
    }

    #[test]
    fn mapa_denso_nao_explode_a_conta_das_intersecoes() {
        // 4 000 segmentos passando pelo alcance do cursor + duas linhas que se cruzam exatamente sob ele:
        // com todas contra todas seriam ~8 milhões de testes por movimento; com o teto é instantâneo, e a
        // interseção certa (entre as peças mais perto do cursor) continua sendo achada.
        let mut g = vec![linha((-1.0, 0.0), (1.0, 0.0)), linha((0.0, -1.0), (0.0, 1.0))];
        for i in 0..4000 {
            let y = 0.4 + (i as f64) * 0.0001;
            g.push(linha((-50.0, y + 10.0), (50.0, y - 9.0)));
        }
        let d = doc_com(g);
        let inicio = std::time::Instant::now();
        let a = achar(&d, None, Ponto::novo(0.05, 0.05), 20.0, &so(TipoSnap::Intersecao)).unwrap();
        assert!(a.ponto.distancia(Ponto::novo(0.0, 0.0)) < 1e-9, "{:?}", a.ponto);
        assert!(inicio.elapsed().as_secs_f64() < 2.0, "demorou {:?}", inicio.elapsed());
    }

    /// Sorteio de semente fixa, de 0 a 1.
    fn sorteio(s: &mut u64) -> f64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        (*s >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Uma forma qualquer perto de `(ox, oy)`, inclusive enorme, quase reta e sem snap.
    fn forma_sorteada(s: &mut u64, ox: f64, oy: f64) -> Geometria {
        let p = Ponto::novo(ox + (sorteio(s) * 200.0).round(), oy + (sorteio(s) * 200.0).round());
        let mut v = |bulges: &[f64]| -> Vec<Vertice> {
            bulges.iter().map(|b| Vertice { p: Ponto::novo(p.x + sorteio(s) * 40.0, p.y + sorteio(s) * 40.0), bulge: *b }).collect()
        };
        let (reta, curva, quase_reta) = (v(&[0.0; 4]), v(&[0.4, -2.5, 0.0, 1.0]), v(&[1e-7, 0.0]));
        let (raio, inicio, fim) = (1.0 + sorteio(s) * 20.0, sorteio(s) * 360.0, sorteio(s) * 360.0);
        let fechada = sorteio(s) < 0.5;
        match (sorteio(s) * 13.0) as u32 {
            0..=2 => Geometria::Linha { a: p, b: reta[0].p },
            3 => Geometria::Linha { a: Ponto::novo(p.x - 1e7, p.y - 1e7), b: Ponto::novo(p.x + 1e7, p.y + 1e7) },
            4 => Geometria::Polilinha { vertices: reta, fechada },
            5 => Geometria::Polilinha { vertices: curva, fechada },
            6 => Geometria::Polilinha { vertices: quase_reta, fechada },
            7 => Geometria::Circulo { centro: p, raio: if fechada { raio } else { raio * 1e5 } },
            8 => Geometria::Arco { centro: p, raio, inicio, fim },
            9 => Geometria::Texto { ponto: p, altura: 2.5, rotacao: 30.0, conteudo: "T".into(), h: crate::documento::AlinhaH::Centro, v: crate::documento::AlinhaV::Meio },
            10 => Geometria::Insercao { bloco: 0, ponto: p, escala_x: 1.0, escala_y: 1.0, rotacao: 0.0 },
            11 => Geometria::Ponto { p },
            _ => Geometria::Hachura { contornos: vec![reta], padrao: Vec::new(), nome: String::new() },
        }
    }

    /// Confere, em muitos pontos sorteados, que olhar só as caixas dá o mesmo que olhar todas as entidades.
    fn conferir(d: &Documento, s: &mut u64, (ox, oy): (f64, f64), etapa: &str) {
        let mut todos = ModosSnap::default();
        todos.definir(TipoSnap::Tangente, true);
        todos.definir(TipoSnap::Proximo, true);
        let mut achados = 0;
        for i in 0..400 {
            let c = Ponto::novo(ox + sorteio(s) * 260.0 - 20.0, oy + sorteio(s) * 260.0 - 20.0);
            let base = (i % 2 == 0).then(|| Ponto::novo(ox + sorteio(s) * 200.0, oy + sorteio(s) * 200.0));
            let modos = if i % 3 == 0 { so(TipoSnap::TODOS[i % 9]) } else if i % 3 == 1 { todos } else { ModosSnap::default() };
            let tolerancia = [0.5, 3.0, 25.0][i / 9 % 3];
            let completa = achar_entre(d.entidades().iter().filter(|e| d.visivel(e)), base, c, tolerancia, &modos);
            assert_eq!(achar(d, base, c, tolerancia, &modos), completa, "{etapa}, cursor {c:?}, alcance {tolerancia}");
            achados += usize::from(completa.is_some());
        }
        assert!(achados > 100, "{etapa}: só {achados} pontos grudaram, o teste não prova nada");
    }

    #[test]
    fn olhar_so_as_caixas_da_o_mesmo_que_a_busca_completa_tambem_depois_de_editar() {
        use crate::documento::Mudanca;
        let s = &mut 0x9E37_79B9_7F4A_7C15_u64;
        for origem in [(0.0, 0.0), (650_000.0, 9_120_000.0)] {
            let mut d = Documento::default();
            for camada in 0..2 {
                if camada == 1 {
                    let i = d.nova_camada("B", None).unwrap();
                    d.definir_camada_atual(i).unwrap();
                }
                for _ in 0..150 {
                    d.adicionar_geometria(forma_sorteada(s, origem.0, origem.1));
                }
            }
            conferir(&d, s, origem, "aberto");
            let ids: Vec<_> = d.entidades().iter().map(|e| e.id).collect();
            let mudancas = ids.iter().step_by(3).map(|id| if id % 2 == 0 { Mudanca::Remover(*id) } else { Mudanca::Trocar(*id, forma_sorteada(s, origem.0, origem.1)) });
            d.aplicar_mudancas(mudancas.collect());
            conferir(&d, s, origem, "editado");
            assert!(d.desfazer());
            conferir(&d, s, origem, "desfeito");
            assert!(d.refazer());
            conferir(&d, s, origem, "refeito");
            // Direto na camada, sem subir a versão: a visibilidade vale na hora.
            d.camadas[0].congelada = true;
            conferir(&d, s, origem, "camada congelada");
            d.camadas[0].congelada = false;
            conferir(&d, s, origem, "camada de volta");
            conferir(&d.copia_sem_historico(), s, origem, "outro documento de mesma versão");
        }
    }

    #[test]
    fn quadrante_e_centro_do_arco() {
        let d = doc_com(vec![Geometria::Arco { centro: Ponto::novo(0.0, 0.0), raio: 5.0, inicio: 0.0, fim: 180.0 }]);
        let q = achar(&d, None, Ponto::novo(0.1, 5.1), 1.0, &so(TipoSnap::Quadrante)).unwrap();
        assert!(q.ponto.distancia(Ponto::novo(0.0, 5.0)) < 1e-9);
        assert!(achar(&d, None, Ponto::novo(0.0, -5.0), 1.0, &so(TipoSnap::Quadrante)).is_none(), "fora da varredura do arco");
        assert_eq!(achar(&d, None, Ponto::novo(0.2, 0.1), 1.0, &so(TipoSnap::Centro)).unwrap().ponto, Ponto::novo(0.0, 0.0));
    }

    #[test]
    fn mais_proximo_so_vale_sem_outro_e_desligado_nao_acha_nada() {
        let d = doc_com(vec![linha((0.0, 0.0), (10.0, 0.0))]);
        let a = achar(&d, None, Ponto::novo(3.7, 0.4), 1.0, &so(TipoSnap::Proximo)).unwrap();
        assert_eq!(a.ponto, Ponto::novo(3.7, 0.0));
        assert!(achar(&d, None, Ponto::novo(3.7, 0.4), 1.0, &so(TipoSnap::Extremidade)).is_none());
        let mut ligados = ModosSnap::default();
        ligados.definir(TipoSnap::Proximo, true);
        let perto_da_ponta = achar(&d, None, Ponto::novo(0.3, 0.2), 1.0, &ligados).unwrap();
        assert_eq!(perto_da_ponta.tipo, TipoSnap::Extremidade);
    }

    #[test]
    fn bulge_da_polilinha_e_arco_exato() {
        // Meio círculo de (0,0) a (10,0) (bulge 1, anti-horário: passa por baixo): centro (5,0), raio 5.
        let v = |x, y, b| Vertice { p: Ponto::novo(x, y), bulge: b };
        let d = doc_com(vec![Geometria::Polilinha { vertices: vec![v(0.0, 0.0, 1.0), v(10.0, 0.0, 0.0)], fechada: false }]);
        let m = achar(&d, None, Ponto::novo(5.1, -5.1), 1.0, &so(TipoSnap::Meio)).unwrap();
        assert!(m.ponto.distancia(Ponto::novo(5.0, -5.0)) < 1e-9, "anti-horário: o arco passa por baixo");
    }
}
