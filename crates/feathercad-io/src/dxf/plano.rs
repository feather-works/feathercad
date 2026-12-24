//! O plano do objeto (OCS, `210/220/230`): leva para o desenho o que foi desenhado virado para baixo ou de lado.

use std::collections::{HashMap, HashSet};
use std::f64::consts::TAU;

use feathercad_core::documento::{AlinhaH, Bloco, Geometria, NovaEntidade};
use feathercad_core::edicao::{pontos_da_polilinha, transformar};
use feathercad_core::geom::{amostrar_arco, normalizar_graus, varredura_graus, Ponto, Transf, Vertice};

use super::Objeto;

/// Por linhas: `[x, y, z]` do desenho a partir de `[x, y, z]` do objeto.
type Matriz = [[f64; 3]; 3];

/// Índices a partir daqui são de [`Vistas`], até o fim da leitura dizer quantos blocos o arquivo tem.
const DE_VISTA: usize = usize::MAX / 2;
/// Tetos contra arquivo absurdo (um bloco de lado que se insere em si mesmo criaria vistas sem fim).
const VISTAS_MAXIMAS: usize = 5000;
const ENTIDADES_MAXIMAS: usize = 500_000;

fn vezes(m: &Matriz, n: &Matriz) -> Matriz {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| m[i][k] * n[k][j]).sum()))
}

fn aplicar(m: &Matriz, p: Ponto) -> Ponto {
    let l = |i: usize| m[i][0] * p.x + m[i][1] * p.y + m[i][2] * p.z;
    Ponto::novo3d(l(0), l(1), l(2))
}

fn mais(a: Ponto, b: Ponto) -> Ponto {
    Ponto::novo3d(a.x + b.x, a.y + b.y, a.z + b.z)
}

/// A direção da extrusão, com tamanho 1. Sem ela (ou nula), para cima.
pub(super) fn normal(o: &Objeto<'_>) -> [f64; 3] {
    let n = [o.numero(210).unwrap_or(0.0), o.numero(220).unwrap_or(0.0), o.numero(230).unwrap_or(1.0)];
    let t = n[0].hypot(n[1]).hypot(n[2]);
    if t > 1e-9 && t.is_finite() { n.map(|c| c / t) } else { [0.0, 0.0, 1.0] }
}

pub(super) fn inclinado(n: [f64; 3]) -> bool {
    n[0].hypot(n[1]) > 1e-5
}

/// Os eixos do objeto no desenho: o "algoritmo do eixo arbitrário" da referência do DXF.
fn eixos(n: [f64; 3]) -> Matriz {
    let [nx, ny, nz] = n;
    let x = if nx.abs() < 1.0 / 64.0 && ny.abs() < 1.0 / 64.0 { [nz, 0.0, -nx] } else { [-ny, nx, 0.0] };
    let t = x[0].hypot(x[1]).hypot(x[2]);
    let x = x.map(|c| c / t);
    let y = [ny * x[2] - nz * x[1], nz * x[0] - nx * x[2], nx * x[1] - ny * x[0]];
    std::array::from_fn(|i| [x[i], y[i], n[i]])
}

/// Os blocos vistos por outro plano: cada (bloco, giro no espaço) vira um bloco a mais, com o conteúdo já no lugar.
#[derive(Default)]
pub(super) struct Vistas {
    lista: Vec<(usize, Matriz)>,
    por_chave: HashMap<(usize, [i64; 9]), usize>,
}

impl Vistas {
    /// Põe no desenho a entidade lida nas coordenadas do objeto. `None`: vista de cima, não aparece (texto ou área de perfil).
    /// shortcut: a virada para baixo guarda o Z como veio, o que só se nota girando a vista; trocar o sinal se alguém precisar.
    pub(super) fn por_no_desenho(&mut self, o: &Objeto<'_>, mut e: NovaEntidade) -> Option<NovaEntidade> {
        let n = normal(o);
        if !inclinado(n) {
            if n[2] < 0.0 {
                let t = Transf { a: -1.0, ..Transf::IDENTIDADE };
                e.geometria = texto_legivel(&e.geometria, &t).unwrap_or_else(|| transformar(&e.geometria, &t));
            }
            return Some(e);
        }
        let escala_z = o.numero(43).filter(|_| o.tipo == "INSERT").unwrap_or(1.0);
        e.geometria = self.projetar(&e.geometria, &eixos(n), Ponto::novo(0.0, 0.0), Some(escala_z))?;
        Some(e)
    }

    /// `geo` levada por `m` e depois por `t`, com o Z. Curva vira polilinha: de lado, círculo é elipse.
    fn projetar(&mut self, geo: &Geometria, m: &Matriz, t: Ponto, escala_z: Option<f64>) -> Option<Geometria> {
        let p = |q: Ponto| mais(aplicar(m, q), t);
        let linha = |pts: Vec<Ponto>, fechada| Geometria::Polilinha { vertices: pts.into_iter().map(|q| Vertice { p: p(q), bulge: 0.0 }).collect(), fechada };
        let planta = Transf { a: m[0][0], b: m[1][0], c: m[0][1], d: m[1][1], e: t.x, f: t.y };
        let tamanho = |j: usize| m[0][j].hypot(m[1][j]).hypot(m[2][j]);
        let de_perfil = planta.determinante().abs() < 1e-6 * tamanho(0) * tamanho(1);
        Some(match geo {
            Geometria::Linha { a, b } => Geometria::Linha { a: p(*a), b: p(*b) },
            Geometria::Ponto { p: q } => Geometria::Ponto { p: p(*q) },
            Geometria::Face3D { p1, p2, p3, p4 } => Geometria::Face3D { p1: p(*p1), p2: p(*p2), p3: p(*p3), p4: p(*p4) },
            Geometria::Polilinha { vertices, fechada } => linha(pontos_da_polilinha(vertices, *fechada), *fechada),
            Geometria::Circulo { centro, raio } => {
                let mut pts = amostrar_arco(*centro, *raio, 0.0, TAU, raio / 500.0);
                pts.pop();
                linha(pts, true)
            }
            Geometria::Arco { centro, raio, inicio, fim } => linha(amostrar_arco(*centro, *raio, inicio.to_radians(), varredura_graus(*inicio, *fim).to_radians(), raio / 500.0), false),
            Geometria::Texto { .. } | Geometria::Hachura { .. } | Geometria::Imagem { .. } if de_perfil => return None,
            Geometria::Texto { .. } => texto_legivel(geo, &planta)?,
            Geometria::Hachura { contornos, .. } => {
                let mut nova = transformar(geo, &planta);
                if let Geometria::Hachura { contornos: novos, .. } = &mut nova {
                    *novos = contornos.iter().map(|c| pontos_da_polilinha(c, true).into_iter().map(|q| Vertice { p: p(q), bulge: 0.0 }).collect()).collect();
                }
                nova
            }
            Geometria::Imagem { origem, u, v, arquivo } => Geometria::Imagem { origem: p(*origem), u: aplicar(m, *u), v: aplicar(m, *v), arquivo: arquivo.clone() },
            Geometria::Insercao { bloco, ponto, escala_x, escala_y, rotacao } => {
                let (s, c) = rotacao.to_radians().sin_cos();
                let z = escala_z.unwrap_or(if (escala_x.abs() - escala_y.abs()).abs() < 1e-9 { escala_x.abs() } else { 1.0 });
                let dentro = [[c * escala_x, -s * escala_y, 0.0], [s * escala_x, c * escala_y, 0.0], [0.0, 0.0, z]];
                Geometria::Insercao { bloco: self.vista(*bloco, vezes(m, &dentro))?, ponto: p(*ponto), escala_x: 1.0, escala_y: 1.0, rotacao: 0.0 }
            }
        })
    }

    fn vista(&mut self, bloco: usize, m: Matriz) -> Option<usize> {
        // Uma vista de outra vista é a do bloco original pelos dois giros.
        let (bloco, m) = match bloco.checked_sub(DE_VISTA) {
            Some(k) => self.lista.get(k).map(|(b, dela)| (*b, vezes(&m, dela)))?,
            None => (bloco, m),
        };
        let chave = (bloco, std::array::from_fn(|i| (m[i / 3][i % 3] * 1e9).round() as i64));
        if let Some(k) = self.por_chave.get(&chave) {
            return Some(DE_VISTA + k);
        }
        if self.lista.len() >= VISTAS_MAXIMAS || m.iter().flatten().any(|c| !c.is_finite()) {
            return None;
        }
        self.por_chave.insert(chave, self.lista.len());
        self.lista.push((bloco, m));
        Some(DE_VISTA + self.lista.len() - 1)
    }

    /// No fim da leitura: cria os blocos das vistas e aponta as inserções para eles.
    pub(super) fn montar(mut self, blocos: &mut Vec<Bloco>, entidades: &mut [NovaEntidade]) {
        if self.lista.is_empty() {
            return;
        }
        let do_arquivo = blocos.len();
        let mut nomes: HashSet<String> = blocos.iter().map(|b| b.nome.to_lowercase()).collect();
        let (mut k, mut total) = (0, 0);
        // A lista cresce enquanto se anda nela: bloco dentro de bloco.
        while let Some((bloco, m)) = self.lista.get(k).copied() {
            k += 1;
            let origem = &blocos[..do_arquivo].get(bloco);
            let base = origem.map_or(Ponto::novo(0.0, 0.0), |b| b.base);
            let volta = aplicar(&m, Ponto::novo3d(-base.x, -base.y, -base.z));
            let mut conteudo = Vec::new();
            for e in origem.iter().flat_map(|b| &b.entidades) {
                if total >= ENTIDADES_MAXIMAS {
                    break;
                }
                if let Some(geometria) = self.projetar(&e.geometria, &m, volta, None) {
                    total += 1;
                    conteudo.push(NovaEntidade { geometria, ..e.clone() });
                }
            }
            let raiz = origem.map_or_else(String::new, |b| b.nome.replace('*', "_"));
            let nome = (k..).map(|n| format!("{raiz}_VISTA{n}")).find(|n| nomes.insert(n.to_lowercase())).unwrap_or(raiz);
            blocos.push(Bloco { nome, base: Ponto::novo(0.0, 0.0), entidades: conteudo });
        }
        for e in blocos.iter_mut().flat_map(|b| &mut b.entidades).chain(entidades) {
            if let Geometria::Insercao { bloco, .. } = &mut e.geometria {
                if let Some(k) = bloco.checked_sub(DE_VISTA) {
                    *bloco = do_arquivo + k;
                }
            }
        }
    }
}

/// O texto no lugar que ocupa depois de `t`, sem ficar ao contrário: se `t` espelha, troca o lado em que ele se apoia.
fn texto_legivel(geo: &Geometria, t: &Transf) -> Option<Geometria> {
    let Geometria::Texto { rotacao, h, .. } = geo else { return None };
    let mut novo = transformar(geo, t);
    if let Geometria::Texto { rotacao: giro, h: lado, .. } = &mut novo {
        let (s, c) = rotacao.to_radians().sin_cos();
        let (x, y) = (t.a * c + t.c * s, t.b * c + t.d * s);
        let espelha = t.determinante() < 0.0;
        *giro = normalizar_graus(if espelha { (-y).atan2(-x) } else { y.atan2(x) }.to_degrees());
        *lado = match h {
            AlinhaH::Esquerda if espelha => AlinhaH::Direita,
            AlinhaH::Direita if espelha => AlinhaH::Esquerda,
            _ => *h,
        };
    }
    Some(novo)
}
