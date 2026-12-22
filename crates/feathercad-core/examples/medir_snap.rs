//! Mede o snap por movimento do mouse em desenhos sintéticos (linhas, polilinhas com e sem arco, círculos, arcos, textos
//! e blocos, fora de ordem no plano). Uso: `cargo run --release --example medir_snap`.

use std::time::Instant;

use feathercad_core::documento::{AlinhaH, AlinhaV, Bloco, Camada, Documento, Espaco, Geometria, NovaEntidade, Propriedades};
use feathercad_core::geom::{Ponto, Vertice};
use feathercad_core::snap::{achar, ModosSnap};

/// Sorteio de semente fixa, de 0 a 1.
fn sorteio(s: &mut u64) -> f64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    (*s >> 11) as f64 / (1u64 << 53) as f64
}

fn forma(i: usize, x: f64, y: f64) -> Geometria {
    let p = Ponto::novo(x, y);
    let v = |dx: f64, dy: f64, bulge: f64| Vertice { p: Ponto::novo(x + dx, y + dy), bulge };
    match i % 20 {
        0..=9 => Geometria::Linha { a: p, b: Ponto::novo(x + 30.0, y + 20.0) },
        10..=12 => Geometria::Polilinha { vertices: vec![v(0.0, 0.0, 0.0), v(25.0, 0.0, 0.0), v(25.0, 15.0, 0.0), v(0.0, 15.0, 0.0)], fechada: true },
        13 | 14 => Geometria::Polilinha { vertices: vec![v(0.0, 0.0, 0.4), v(20.0, 0.0, 0.0), v(20.0, 20.0, -0.4), v(0.0, 20.0, 0.0)], fechada: false },
        15 => Geometria::Circulo { centro: p, raio: 12.0 },
        16 => Geometria::Arco { centro: p, raio: 15.0, inicio: 20.0, fim: 200.0 },
        17 | 18 => Geometria::Texto { ponto: p, altura: 2.5, rotacao: 0.0, conteudo: format!("T{i}"), h: AlinhaH::Esquerda, v: AlinhaV::Base },
        _ => Geometria::Insercao { bloco: 0, ponto: p, escala_x: 1.0, escala_y: 1.0, rotacao: 0.0 },
    }
}

fn nova(geometria: Geometria) -> NovaEntidade {
    NovaEntidade { camada: 0, cor: None, geometria, props: Propriedades::default(), espaco: Espaco::Modelo }
}

fn memoria_kb() -> i64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines().find_map(|l| l.strip_prefix("VmRSS:")).and_then(|l| l.trim().trim_end_matches(" kB").parse().ok()).unwrap_or(0)
}

/// Média, mediana e pior de `v`, em ms.
fn resumo(mut v: Vec<f64>) -> String {
    v.sort_by(f64::total_cmp);
    format!("média {:.4} | mediana {:.4} | pior {:.4} ms", v.iter().sum::<f64>() / v.len() as f64, v[v.len() / 2], v[v.len() - 1])
}

fn main() {
    let modos = ModosSnap::default();
    for n in [2_000, 50_000, 200_000] {
        let s = &mut 0x9E37_79B9_7F4A_7C15_u64;
        let lado = (n as f64).sqrt() * 40.0;
        let bloco = Bloco { nome: "B".into(), base: Ponto::novo(0.0, 0.0), entidades: vec![nova(forma(0, 0.0, 0.0))] };
        let entidades = (0..n).map(|i| nova(forma(i, sorteio(s) * lado, sorteio(s) * lado))).collect();
        let mut doc = Documento::de_partes_com_blocos(vec![Camada::nova("0", 0xFF_FF_FF)], 0, vec![bloco], entidades);
        let antes = memoria_kb();
        println!("{n} entidades");
        // 12 px de alcance numa tela de 1400 px: um pedaço do desenho (1 px = 1 unidade) e o desenho todo.
        for (nome, tolerancia) in [("de perto", 12.0), ("desenho todo", 12.0 * lado / 1400.0)] {
            let mut cursor = || Ponto::novo(sorteio(s) * lado, sorteio(s) * lado);
            achar(&doc, None, cursor(), tolerancia, &modos);
            let mut achados = 0;
            let tempos = (0..1000).map(|_| {
                let c = cursor();
                let t = Instant::now();
                achados += usize::from(achar(&doc, Some(Ponto::novo(0.0, 0.0)), c, tolerancia, &modos).is_some());
                t.elapsed().as_secs_f64() * 1000.0
            });
            println!("  {nome}: {} ({} de 1000 grudaram)", resumo(tempos.collect()), achados);
        }
        println!("  memória a mais depois das buscas: {} kB (documento em {antes} kB)", memoria_kb() - antes);
        let depois_de_editar = (0..30).map(|_| {
            let p = Ponto::novo(sorteio(s) * lado, sorteio(s) * lado);
            doc.adicionar_linha(p, Ponto::novo(p.x + 5.0, p.y));
            let t = Instant::now();
            std::hint::black_box(achar(&doc, None, p, 12.0, &modos));
            t.elapsed().as_secs_f64() * 1000.0
        });
        println!("  1º movimento depois de editar: {}", resumo(depois_de_editar.collect()));
    }
}
