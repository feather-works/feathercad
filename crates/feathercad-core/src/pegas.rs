//! Pegas (grips): os quadradinhos dos objetos selecionados. Clicar numa e clicar no destino estica, move ou muda o raio;
//! pegas de objetos diferentes no mesmo lugar vão juntas. Coordenada digitada, snap, orto e Esc são os da sessão.

use crate::documento::{cantos_da_imagem, AlinhaH, AlinhaV, Documento, Geometria, Id, Mudanca, LARGURA_DO_CARACTERE, PROFUNDIDADE_MAXIMA};
use crate::edicao::{caixa_da_entidade, esticar, retangulo, transformar};
use crate::edicao_sessao::PREVIA_MAXIMA;
use crate::explodir::{meio_do_trecho, pecas_da_insercao, trechos};
use crate::geom::{arco_por_3_pontos, varredura_graus, Ponto, Transf};
use crate::sessao::{Ferramenta, Mensagem, Sessao};

/// Com mais objetos selecionados que isto as pegas não aparecem (o `GRIPOBJLIMIT` do AutoCAD).
pub const OBJETOS_MAXIMOS: usize = 100;
/// Nem com mais pegas que isto: seriam uma mancha, e o mouse as percorre a cada movimento.
const PEGAS_MAXIMAS: usize = 2000;

/// O que a pega puxa.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Parte {
    /// Uma ponta ou vértice: só ele anda.
    Vertice,
    /// O meio de um trecho de polilinha: o reto anda inteiro, o arco muda de curvatura.
    Trecho(usize),
    /// O objeto todo.
    Inteiro,
    /// Um quadrante do círculo.
    Raio,
    ArcoInicio,
    ArcoMeio,
    ArcoFim,
    /// Um canto da imagem: ela cresce ou encolhe a partir do canto oposto, sem deformar.
    Canto(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pega {
    pub id: Id,
    pub ponto: Ponto,
    pub parte: Parte,
}

fn no_circulo(centro: Ponto, raio: f64, graus: f64) -> Ponto {
    let (s, c) = graus.to_radians().sin_cos();
    Ponto::novo3d(centro.x + raio * c, centro.y + raio * s, centro.z)
}

/// Início, meio e fim do arco.
fn pontos_do_arco(centro: Ponto, raio: f64, inicio: f64, fim: f64) -> [Ponto; 3] {
    [inicio, inicio + varredura_graus(inicio, fim) / 2.0, fim].map(|g| no_circulo(centro, raio, g))
}

/// As pegas de uma forma. Trecho de polilinha menor que `trecho_minimo` fica sem a do meio (só taparia as dos vértices).
fn pegas_da(geo: &Geometria, trecho_minimo: f64, f: &mut impl FnMut(Ponto, Parte)) {
    match geo {
        Geometria::Linha { a, b } => {
            f(*a, Parte::Vertice);
            f(*b, Parte::Vertice);
            f(meio_do_trecho(*a, *b, 0.0), Parte::Inteiro);
        }
        Geometria::Polilinha { vertices, fechada } => {
            vertices.iter().for_each(|v| f(v.p, Parte::Vertice));
            for (i, (a, b, bulge)) in trechos(vertices, *fechada).enumerate() {
                if a.distancia(b) > trecho_minimo {
                    f(meio_do_trecho(a, b, bulge), Parte::Trecho(i));
                }
            }
        }
        Geometria::Circulo { centro, raio } => {
            f(*centro, Parte::Inteiro);
            [0.0, 90.0, 180.0, 270.0].into_iter().for_each(|g| f(no_circulo(*centro, *raio, g), Parte::Raio));
        }
        Geometria::Arco { centro, raio, inicio, fim } => {
            f(*centro, Parte::Inteiro);
            let [i, m, u] = pontos_do_arco(*centro, *raio, *inicio, *fim);
            f(i, Parte::ArcoInicio);
            f(m, Parte::ArcoMeio);
            f(u, Parte::ArcoFim);
        }
        Geometria::Texto { ponto, .. } | Geometria::Insercao { ponto, .. } | Geometria::Ponto { p: ponto } => f(*ponto, Parte::Inteiro),
        Geometria::Hachura { contornos, .. } => contornos.iter().flatten().for_each(|v| f(v.p, Parte::Vertice)),
        Geometria::Face3D { p1, p2, p3, p4 } => [p1, p2, p3, p4].into_iter().for_each(|p| f(*p, Parte::Vertice)),
        Geometria::Imagem { origem, u, v, .. } => {
            let c = cantos_da_imagem(*origem, *u, *v);
            c.into_iter().enumerate().for_each(|(i, p)| f(p, Parte::Canto(i)));
            f(meio_do_trecho(c[0], c[2], 0.0), Parte::Inteiro);
        }
    }
}

/// A forma depois de levar a pega de `de` para `para`; `None` se não dá (raio nulo, arco com os pontos alinhados…).
fn puxar(geo: &Geometria, parte: Parte, de: Ponto, para: Ponto) -> Option<Geometria> {
    let (dx, dy) = (para.x - de.x, para.y - de.y);
    match (geo, parte) {
        (_, Parte::Inteiro) => Some(transformar(geo, &Transf::mover(dx, dy))),
        (_, Parte::Vertice) => esticar(geo, (de, de), dx, dy),
        (Geometria::Circulo { centro, .. }, Parte::Raio) => com_raio(*centro, centro.distancia(para)),
        (Geometria::Arco { centro, raio, inicio, fim }, _) => {
            let [i, m, f] = pontos_do_arco(*centro, *raio, *inicio, *fim);
            let a = match parte {
                Parte::ArcoInicio => arco_por_3_pontos(para, m, f),
                Parte::ArcoMeio => arco_por_3_pontos(i, para, f),
                _ => arco_por_3_pontos(i, m, para),
            }?;
            Some(Geometria::Arco { centro: Ponto { z: centro.z, ..a.centro }, raio: a.raio, inicio: a.inicio, fim: a.fim })
        }
        (Geometria::Polilinha { vertices, fechada }, Parte::Trecho(i)) => {
            let mut vertices = vertices.clone();
            let j = (i + 1) % vertices.len().max(1);
            let (a, b) = (*vertices.get(i)?, *vertices.get(j)?);
            if a.bulge.abs() < 1e-9 {
                for k in [i, j] {
                    let p = &mut vertices[k].p;
                    (p.x, p.y) = (p.x + dx, p.y + dy);
                }
            } else {
                // Quanto o caminho vira em `para` é metade da varredura do arco que passa por ali.
                let ((ux, uy), (vx, vy)) = ((para.x - a.p.x, para.y - a.p.y), (b.p.x - para.x, b.p.y - para.y));
                let bulge = ((ux * vy - uy * vx).atan2(ux * vx + uy * vy) / 2.0).tan();
                vertices[i].bulge = Some(bulge).filter(|b| b.abs() < 1e4)?;
            }
            Some(Geometria::Polilinha { vertices, fechada: *fechada })
        }
        (Geometria::Imagem { origem, u, v, .. }, Parte::Canto(i)) => {
            let oposto = cantos_da_imagem(*origem, *u, *v)[(i + 2) % 4];
            let (ex, ey) = (de.x - oposto.x, de.y - oposto.y);
            let fator = ((para.x - oposto.x) * ex + (para.y - oposto.y) * ey) / (ex * ex + ey * ey);
            (fator.is_finite() && fator > 1e-6).then(|| transformar(geo, &Transf::escalar(oposto, fator)))
        }
        _ => None,
    }
}

fn com_raio(centro: Ponto, raio: f64) -> Option<Geometria> {
    (raio.is_finite() && raio > 1e-12).then_some(Geometria::Circulo { centro, raio })
}

/// A forma em traços simples, para a prévia: bloco aberto nas peças (ou só a caixa, se tem muitas), texto como a caixa
/// dele, hachura como o contorno.
fn silhueta(doc: &Documento, geo: Geometria, nivel: u8, saida: &mut Vec<Geometria>) {
    if saida.len() >= PREVIA_MAXIMA {
        return;
    }
    match &geo {
        Geometria::Insercao { bloco, .. } => {
            let pesado = doc.blocos().get(*bloco).is_some_and(|b| b.entidades.len() > PREVIA_MAXIMA);
            if pesado || nivel >= PROFUNDIDADE_MAXIMA {
                saida.extend(caixa_da_entidade(doc, &geo).map(|(min, max)| retangulo(min, max)));
                return;
            }
            for n in pecas_da_insercao(doc, &geo).unwrap_or_default() {
                if doc.camadas().get(n.camada).is_some_and(|c| c.visivel()) {
                    silhueta(doc, n.geometria, nivel + 1, saida);
                }
            }
        }
        Geometria::Texto { ponto, altura, rotacao, conteudo, h, v } => {
            let largura = altura * LARGURA_DO_CARACTERE * conteudo.chars().count() as f64;
            let x = match h {
                AlinhaH::Esquerda => 0.0,
                AlinhaH::Centro => -largura / 2.0,
                AlinhaH::Direita => -largura,
            };
            let y = match v {
                AlinhaV::Base | AlinhaV::Baixo => 0.0,
                AlinhaV::Meio => -altura / 2.0,
                AlinhaV::Topo => -altura,
            };
            let caixa = retangulo(Ponto::novo(ponto.x + x, ponto.y + y), Ponto::novo(ponto.x + x + largura, ponto.y + y + altura));
            saida.push(transformar(&caixa, &Transf::girar(*ponto, *rotacao)));
        }
        Geometria::Hachura { contornos, .. } => saida.extend(contornos.iter().filter(|c| !c.is_empty()).map(|c| Geometria::Polilinha { vertices: c.clone(), fechada: true })),
        _ => saida.push(geo),
    }
}

impl Sessao {
    /// As pegas da seleção (nenhuma com um comando em andamento, durante o arrasto ou com objetos demais).
    pub fn pegas(&self, doc: &Documento, trecho_minimo: f64) -> Vec<Pega> {
        let livre = matches!(self.ferramenta, Ferramenta::Nenhuma | Ferramenta::Pega { .. }) && self.arrasto.is_none();
        let mut v = Vec::new();
        if !livre || self.selecao.len() > OBJETOS_MAXIMOS {
            return v;
        }
        for e in self.selecao.iter().filter_map(|id| doc.entidade(*id)).filter(|e| doc.visivel(e) && !doc.bloqueada(e)) {
            pegas_da(&e.geometria, trecho_minimo, &mut |ponto, parte| {
                if v.len() <= PEGAS_MAXIMAS {
                    v.push(Pega { id: e.id, ponto, parte });
                }
            });
            if v.len() > PEGAS_MAXIMAS {
                return Vec::new();
            }
        }
        v
    }

    /// Ativa a pega de `ponto` e as dos outros objetos que caem no mesmo lugar (uma por objeto). `false` se não há.
    pub fn pegar(&mut self, doc: &Documento, ponto: Ponto, trecho_minimo: f64) -> bool {
        if self.ferramenta != Ferramenta::Nenhuma || self.janela.is_some() {
            return false;
        }
        let perto = 1e-12 * ponto.x.abs().max(ponto.y.abs()).max(1.0);
        let mut alvos: Vec<Pega> = Vec::new();
        for p in self.pegas(doc, trecho_minimo) {
            if p.ponto.distancia_3d(ponto) <= perto && alvos.iter().all(|a| a.id != p.id) {
                alvos.push(p);
            }
        }
        let achou = !alvos.is_empty();
        if achou {
            self.ferramenta = Ferramenta::Pega { alvos };
        }
        achou
    }

    fn mudar_pela_pega(&mut self, doc: &mut Documento, nova: impl Fn(&Geometria, &Pega) -> Option<Geometria>) {
        let Ferramenta::Pega { alvos } = &self.ferramenta else { return };
        let muda = |a: &Pega| doc.entidade(a.id).filter(|e| !doc.bloqueada(e)).and_then(|e| Some(Mudanca::Trocar(a.id, nova(&e.geometria, a)?)));
        let ms: Vec<Mudanca> = alvos.iter().filter_map(muda).collect();
        if ms.is_empty() {
            return self.dizer(Mensagem::nova("edicao.destinoInvalido"));
        }
        let n = ms.len().to_string();
        doc.aplicar_mudancas(ms);
        self.dizer(Mensagem::nova("edicao.alterados").com("n", &n));
        self.ferramenta = Ferramenta::Nenhuma;
    }

    /// O destino da pega ativa. A seleção fica, para puxar outra.
    pub(crate) fn soltar_pega(&mut self, doc: &mut Documento, para: Ponto) {
        if self.base().is_some_and(|b| b.distancia(para) == 0.0) {
            self.ferramenta = Ferramenta::Nenhuma; // no mesmo lugar: nada a desfazer depois
            return;
        }
        self.mudar_pela_pega(doc, |g, a| puxar(g, a.parte, a.ponto, para));
    }

    /// Texto digitado com a pega ativa: coordenada, distância, o raio (no quadrante do círculo) ou outro comando.
    pub(crate) fn digitar_na_pega(&mut self, doc: &mut Documento, texto: &str) {
        let raio = matches!(&self.ferramenta, Ferramenta::Pega { alvos } if alvos.iter().any(|a| a.parte == Parte::Raio));
        match self.ler_distancia(texto).filter(|_| raio) {
            _ if texto.is_empty() => self.ferramenta = Ferramenta::Nenhuma,
            Some(r) => self.mudar_pela_pega(doc, |g, a| match (g, a.parte) {
                (Geometria::Circulo { centro, .. }, Parte::Raio) => com_raio(*centro, r),
                _ => None,
            }),
            None => {
                self.digitar_ponto_ou_comando(doc, texto);
                self.angulo_travado = None;
            }
        }
    }

    pub(crate) fn previa_da_pega(&self, doc: &Documento, alvos: &[Pega], cursor: Ponto) -> Vec<Geometria> {
        let mut v: Vec<Geometria> = alvos.first().map(|a| Geometria::Linha { a: a.ponto, b: cursor }).into_iter().collect();
        for a in alvos {
            if let Some(g) = doc.entidade(a.id).and_then(|e| puxar(&e.geometria, a.parte, a.ponto, cursor)) {
                silhueta(doc, g, 0, &mut v);
            }
        }
        v
    }

    pub(crate) fn prompt_da_pega(&self, alvos: &[Pega]) -> Mensagem {
        Mensagem::nova(if alvos.iter().any(|a| a.parte == Parte::Raio) { "pega.raio" } else { "pega.destino" })
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::geom::Vertice;

    fn sessao(selecao: std::collections::BTreeSet<Id>) -> Sessao {
        let mut s = Sessao::default();
        s.selecao = selecao;
        s
    }

    fn p(x: f64, y: f64) -> Ponto {
        Ponto::novo(x, y)
    }

    fn v(x: f64, y: f64, bulge: f64) -> Vertice {
        Vertice { p: p(x, y), bulge }
    }

    /// Puxa a pega que está em `de` (numa seleção com todos os objetos).
    fn puxa(d: &mut Documento, de: Ponto, para: Ponto) -> Sessao {
        let mut s = sessao(d.entidades().iter().map(|e| e.id).collect());
        assert!(s.pegar(d, de, 0.0), "não há pega em {de:?}");
        assert_eq!(s.base(), Some(de));
        assert!(s.previa_com(d, para).len() > 1);
        s.clique(d, para);
        s
    }

    fn com(geo: Geometria) -> Documento {
        let mut d = Documento::default();
        d.adicionar_geometria(geo);
        d
    }

    fn unica(d: &Documento) -> Geometria {
        d.entidades()[0].geometria.clone()
    }

    #[test]
    fn linha_estica_pela_ponta_e_anda_pelo_meio_num_passo_so_e_a_selecao_fica() {
        let mut d = com(Geometria::Linha { a: p(0.0, 0.0), b: p(4.0, 0.0) });
        let s = puxa(&mut d, p(4.0, 0.0), p(4.0, 3.0));
        assert_eq!(unica(&d), Geometria::Linha { a: p(0.0, 0.0), b: p(4.0, 3.0) });
        assert_eq!((s.selecionados(), s.ferramenta), (1, Ferramenta::Nenhuma));
        puxa(&mut d, p(2.0, 1.5), p(3.0, 1.5));
        assert_eq!(unica(&d), Geometria::Linha { a: p(1.0, 0.0), b: p(5.0, 3.0) });
        assert!(d.desfazer() && d.desfazer());
        assert_eq!(unica(&d), Geometria::Linha { a: p(0.0, 0.0), b: p(4.0, 0.0) });
    }

    #[test]
    fn linhas_que_se_encontram_andam_juntas_pela_ponta_comum() {
        let mut d = com(Geometria::Linha { a: p(0.0, 0.0), b: p(4.0, 0.0) });
        d.adicionar_linha(p(4.0, 0.0), p(4.0, 5.0));
        puxa(&mut d, p(4.0, 0.0), p(6.0, -1.0));
        assert_eq!(unica(&d), Geometria::Linha { a: p(0.0, 0.0), b: p(6.0, -1.0) });
        assert_eq!(d.entidades()[1].geometria, Geometria::Linha { a: p(6.0, -1.0), b: p(4.0, 5.0) });
        assert!(d.desfazer());
        assert_eq!(unica(&d), Geometria::Linha { a: p(0.0, 0.0), b: p(4.0, 0.0) });
    }

    #[test]
    fn polilinha_vertice_trecho_reto_e_trecho_em_arco() {
        let mut d = com(Geometria::Polilinha { vertices: vec![v(0.0, 0.0, 0.0), v(4.0, 0.0, 1.0), v(4.0, 4.0, 0.0)], fechada: true });
        let vertices = |d: &Documento| match unica(d) {
            Geometria::Polilinha { vertices, fechada: true } => vertices,
            g => panic!("{g:?}"),
        };
        puxa(&mut d, p(2.0, 0.0), p(2.0, -1.0)); // meio do trecho reto: os dois vértices
        assert_eq!(vertices(&d), [v(0.0, -1.0, 0.0), v(4.0, -1.0, 1.0), v(4.0, 4.0, 0.0)]);
        d.desfazer();
        // Meia-volta à direita (o meio está em 6;2); achatar até 5;2 passa por ali e não mexe nas pontas.
        puxa(&mut d, p(6.0, 2.0), p(5.0, 2.0));
        let w = vertices(&d);
        assert!((w[1].bulge - 0.5).abs() < 1e-12 && w[1].p == p(4.0, 0.0), "{w:?}");
        assert!(meio_do_trecho(w[1].p, w[2].p, w[1].bulge).distancia(p(5.0, 2.0)) < 1e-9);
        puxa(&mut d, p(5.0, 2.0), p(3.0, 2.0));
        assert!((vertices(&d)[1].bulge + 0.5).abs() < 1e-12, "do outro lado inverte");
        puxa(&mut d, p(0.0, 0.0), p(-1.0, 0.0));
        assert_eq!(vertices(&d)[0].p, p(-1.0, 0.0));
    }

    #[test]
    fn circulo_e_arco() {
        let c = Geometria::Circulo { centro: p(1.0, 1.0), raio: 2.0 };
        let mut d = com(c.clone());
        puxa(&mut d, p(3.0, 1.0), p(1.0, 6.0));
        assert_eq!(unica(&d), Geometria::Circulo { centro: p(1.0, 1.0), raio: 5.0 });
        puxa(&mut d, p(1.0, 1.0), p(0.0, 0.0));
        assert_eq!(unica(&d), Geometria::Circulo { centro: p(0.0, 0.0), raio: 5.0 });
        // Digitar no quadrante é o raio; zero não vale e a pega continua ativa.
        let mut s = sessao([d.entidades()[0].id].into());
        assert!(s.pegar(&d, p(5.0, 0.0), 0.0));
        s.digitar(&mut d, "0");
        assert!(matches!(s.ferramenta, Ferramenta::Pega { .. }));
        s.digitar(&mut d, "7");
        assert_eq!(unica(&d), Geometria::Circulo { centro: p(0.0, 0.0), raio: 7.0 });

        let mut d = com(Geometria::Arco { centro: p(0.0, 0.0), raio: 2.0, inicio: 0.0, fim: 180.0 });
        let meio = d.entidades()[0].id;
        let s = sessao([meio].into());
        let topo = s.pegas(&d, 0.0).into_iter().find(|q| q.parte == Parte::ArcoMeio).unwrap().ponto;
        puxa(&mut d, topo, p(0.0, 1.0));
        let Geometria::Arco { centro, raio, inicio, fim } = unica(&d) else { panic!() };
        assert!((raio - 2.5).abs() < 1e-9 && centro.distancia(p(0.0, -1.5)) < 1e-9);
        let [i, _, f] = pontos_do_arco(centro, raio, inicio, fim);
        assert!(i.distancia(p(2.0, 0.0)) < 1e-9 && f.distancia(p(-2.0, 0.0)) < 1e-9, "as pontas ficam");
    }

    #[test]
    fn imagem_cresce_pelo_canto_sem_deformar() {
        let mut d = com(Geometria::Imagem { origem: p(0.0, 0.0), u: p(4.0, 0.0), v: p(0.0, 2.0), arquivo: "a.png".into() });
        puxa(&mut d, p(4.0, 2.0), p(8.0, 4.0));
        assert_eq!(unica(&d), Geometria::Imagem { origem: p(0.0, 0.0), u: p(8.0, 0.0), v: p(0.0, 4.0), arquivo: "a.png".into() });
        puxa(&mut d, p(4.0, 2.0), p(5.0, 2.0));
        assert!(matches!(unica(&d), Geometria::Imagem { origem, .. } if origem == p(1.0, 0.0)));
    }

    #[test]
    fn bloco_e_texto_andam_e_a_previa_mostra_as_pecas() {
        let mut d = com(Geometria::Linha { a: p(0.0, 0.0), b: p(4.0, 0.0) });
        let id = d.entidades()[0].id;
        d.criar_bloco_da_selecao("B", p(0.0, 0.0), &[id].into()).unwrap();
        let mut s = sessao([d.entidades()[0].id].into());
        assert!(s.pegar(&d, p(0.0, 0.0), 0.0));
        assert_eq!(s.previa_com(&d, p(1.0, 1.0))[1..], [Geometria::Linha { a: p(1.0, 1.0), b: p(5.0, 1.0) }]);
        puxa(&mut d, p(0.0, 0.0), p(1.0, 1.0));
        assert!(matches!(unica(&d), Geometria::Insercao { ponto, .. } if ponto == p(1.0, 1.0)));
    }

    #[test]
    fn esc_e_ctrl_z_largam_a_pega_e_ponto_digitado_e_relativo_a_ela() {
        let mut d = com(Geometria::Linha { a: p(0.0, 0.0), b: p(4.0, 0.0) });
        let mut s = sessao([d.entidades()[0].id].into());
        let marca = d.marca_do_historico();
        assert!(s.pegar(&d, p(4.0, 0.0), 0.0));
        s.cancelar(&mut d);
        assert_eq!((&s.ferramenta, s.selecionados()), (&Ferramenta::Nenhuma, 1));
        assert!(s.pegar(&d, p(4.0, 0.0), 0.0));
        s.executar(&mut d, "desfazer");
        assert_eq!((&s.ferramenta, d.marca_do_historico()), (&Ferramenta::Nenhuma, marca), "larga a pega, não desfaz a linha");
        assert!(s.pegar(&d, p(4.0, 0.0), 0.0));
        s.clique(&mut d, p(4.0, 0.0));
        assert_eq!(d.marca_do_historico(), marca, "no mesmo lugar não vira passo");
        assert!(s.pegar(&d, p(4.0, 0.0), 0.0));
        s.digitar(&mut d, "@1;2");
        assert_eq!(unica(&d), Geometria::Linha { a: p(0.0, 0.0), b: p(5.0, 2.0) });
    }

    #[test]
    fn sem_pegas_com_comando_objetos_demais_ou_camada_bloqueada() {
        let mut d = Documento::default();
        for i in 0..=OBJETOS_MAXIMOS {
            d.adicionar_linha(p(0.0, i as f64), p(4.0, i as f64));
        }
        let mut s = sessao(d.entidades().iter().map(|e| e.id).collect());
        assert!(s.pegas(&d, 0.0).is_empty());
        s.selecao.pop_first();
        assert_eq!(s.pegas(&d, 0.0).len(), 3 * OBJETOS_MAXIMOS);
        s.executar(&mut d, "mover");
        assert!(s.pegas(&d, 0.0).is_empty());
        s.cancelar(&mut d);
        d.definir_propriedade_de_camadas(&[0], crate::camadas::Propriedade::Bloqueada(true)).unwrap();
        assert!(s.pegas(&d, 0.0).is_empty());
        let mut d = com(Geometria::Polilinha { vertices: (0..5000).map(|i| v(f64::from(i), 0.0, 0.0)).collect(), fechada: false });
        s.selecao = [d.entidades()[0].id].into();
        assert!(s.pegas(&d, 0.0).is_empty() && !s.pegar(&d, p(0.0, 0.0), 0.0));
        d.desfazer();
    }
}
