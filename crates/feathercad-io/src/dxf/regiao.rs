//! O contorno de uma `REGION`. O R2013+ guarda a geometria fora da entidade, na seção `ACDSDATA`, no formato binário
//! do ACIS (SAB): uma lista de registros que apontam uns para os outros pelo número (laço → arestas → curva).
//!
//! Só o que uma região plana usa: reta, círculo, elipse e NURBS. O que fugir disso devolve `None` e a região fica de
//! fora com o aviso, em vez de sair torta. As antigas (R2010 para trás, com o texto cifrado na própria entidade) também.

use std::collections::HashMap;

use feathercad_core::geom::{Ponto, Vertice};

use super::leitor::de_boor;
use super::Objeto;

/// Teto de nós de uma curva: um arquivo estragado não pode pedir gigabytes.
const NOS_MAXIMOS: usize = 100_000;

#[derive(Debug, Clone, Copy)]
enum Campo<'a> {
    Nome(&'a [u8]),
    Ref(i32),
    Inteiro(i32),
    Real(f64),
    Vetor([f64; 3]),
    Outro,
}

type Registro<'a> = Vec<Campo<'a>>;

/// Handle da `REGION` → contornos fechados.
pub(super) fn regioes(objs: &[Objeto<'_>]) -> HashMap<String, Vec<Vec<Vertice>>> {
    objs.iter()
        .filter(|o| o.tipo == "ACDSRECORD")
        .filter_map(|o| {
            let hex: String = o.tags.iter().filter(|(c, _)| *c == 310).map(|(_, v)| v.trim()).collect();
            let bytes = de_hex(&hex)?;
            Some((o.primeiro(320)?.trim().to_uppercase(), contornos(&bytes)?))
        })
        .collect()
}

fn de_hex(hex: &str) -> Option<Vec<u8>> {
    let digito = |b: u8| (b as char).to_digit(16);
    hex.as_bytes().chunks(2).map(|p| Some((digito(p[0])? * 16 + digito(*p.get(1)?)?) as u8)).collect()
}

fn registros(b: &[u8]) -> Option<Vec<Registro<'_>>> {
    if !(b.starts_with(b"ACIS BinaryFile") || b.starts_with(b"ASM BinaryFile4")) {
        return None;
    }
    // O nome (15) e quatro inteiros: versão, registros, entidades e opções.
    let mut resto = b.get(31..)?;
    let mut lista = Vec::new();
    let mut atual = Vec::new();
    while let Some((&tipo, depois)) = resto.split_first() {
        resto = depois;
        let mut pegar = |n: usize| -> Option<&[u8]> {
            let (a, d) = (resto.get(..n)?, resto.get(n..)?);
            resto = d;
            Some(a)
        };
        let real = |v: &[u8]| Some(f64::from_le_bytes(v.try_into().ok()?)).filter(|n| n.is_finite());
        atual.push(match tipo {
            2 => pegar(1).map(|_| Campo::Outro)?,
            3 => pegar(2).map(|_| Campo::Outro)?,
            4 | 21 => Campo::Inteiro(i32::from_le_bytes(pegar(4)?.try_into().ok()?)),
            5 => pegar(4).map(|_| Campo::Outro)?,
            6 => Campo::Real(real(pegar(8)?)?),
            7 => {
                let n = pegar(1)?[0] as usize;
                pegar(n).map(|_| Campo::Outro)?
            }
            8 => {
                let n = u16::from_le_bytes(pegar(2)?.try_into().ok()?) as usize;
                pegar(n).map(|_| Campo::Outro)?
            }
            9 | 18 => {
                let n = u32::from_le_bytes(pegar(4)?.try_into().ok()?) as usize;
                pegar(n).map(|_| Campo::Outro)?
            }
            12 => Campo::Ref(i32::from_le_bytes(pegar(4)?.try_into().ok()?)),
            13 | 14 => {
                let n = pegar(1)?[0] as usize;
                Campo::Nome(pegar(n)?)
            }
            10 | 11 | 15 | 16 => Campo::Outro,
            17 => {
                lista.push(std::mem::take(&mut atual));
                continue;
            }
            19 | 20 => {
                let v = pegar(24)?;
                Campo::Vetor([real(&v[..8])?, real(&v[8..16])?, real(&v[16..])?])
            }
            22 => pegar(16).map(|_| Campo::Outro)?,
            _ => {
                // Depois do último registro vem o fim do arquivo ("End-of-ACIS-data"), que não interessa.
                return (!lista.is_empty()).then_some(lista);
            }
        });
    }
    Some(lista)
}

fn eh(r: &Registro<'_>, nome: &[u8]) -> bool {
    matches!(r.first(), Some(Campo::Nome(n)) if *n == nome)
}

/// O registro para onde aponta o campo `i` de `r`.
fn alvo<'r, 'a>(lista: &'r [Registro<'a>], r: &Registro<'_>, i: usize) -> Option<(usize, &'r Registro<'a>)> {
    let Some(Campo::Ref(n)) = r.get(i) else { return None };
    let n = usize::try_from(*n).ok()?;
    Some((n, lista.get(n)?))
}

fn contornos(bytes: &[u8]) -> Option<Vec<Vec<Vertice>>> {
    let lista = registros(bytes)?;
    // Corpo com matriz própria: a geometria não está no lugar em que aparece.
    if lista.iter().any(|r| eh(r, b"transform")) {
        return None;
    }
    let lacos: Option<Vec<_>> = lista.iter().filter(|r| eh(r, b"loop")).map(|r| laco(&lista, r)).collect();
    lacos.filter(|l| !l.is_empty())
}

/// `loop`: nome, atributo, número, histórico, próximo laço, **primeira meia-aresta**, face.
/// `coedge`: nome, atributo, número, histórico, **próxima**, anterior, parceira, **aresta**, sentido, laço.
fn laco(lista: &[Registro<'_>], r: &Registro<'_>) -> Option<Vec<Vertice>> {
    let (primeira, mut meia) = alvo(lista, r, 5)?;
    let mut trechos: Vec<Vec<Vertice>> = Vec::new();
    loop {
        if !eh(meia, b"coedge") || trechos.len() > lista.len() {
            return None;
        }
        trechos.push(aresta(lista, alvo(lista, meia, 7)?.1)?);
        let (n, proxima) = alvo(lista, meia, 4)?;
        if n == primeira {
            break;
        }
        meia = proxima;
    }
    emendar(trechos)
}

/// `edge`: nome, atributo, número, histórico, vértice inicial, parâmetro, vértice final, parâmetro, meia-aresta, curva.
fn aresta(lista: &[Registro<'_>], r: &Registro<'_>) -> Option<Vec<Vertice>> {
    let vertice = |i: usize| -> Option<Ponto> {
        let v = alvo(lista, r, i).filter(|(_, v)| eh(v, b"vertex"))?.1;
        let p = v.iter().rev().find(|c| matches!(c, Campo::Ref(_)))?;
        let Campo::Ref(n) = p else { return None };
        let p = lista.get(usize::try_from(*n).ok()?).filter(|p| eh(p, b"point"))?;
        p.iter().find_map(|c| if let Campo::Vetor([x, y, _]) = c { Some(Ponto::novo(*x, *y)) } else { None })
    };
    let (Some(Campo::Real(t0)), Some(Campo::Real(t1))) = (r.get(5), r.get(7)) else { return None };
    let (a, b) = (vertice(4)?, vertice(6)?);
    let curva = alvo(lista, r, 9)?.1;
    if eh(curva, b"straight") {
        return Some(vec![reto(a), reto(b)]);
    }
    // Aresta ao contrário da curva: o parâmetro vem com o sinal trocado. As pontas dizem qual dos dois é.
    [(*t0, *t1), (-*t0, -*t1)].into_iter().find_map(|(t0, t1)| {
        let v = if eh(curva, b"ellipse") { elipse(curva, t0, t1)? } else { nurbs(curva, t0, t1)? };
        (perto(v.first()?.p, a) && perto(v.last()?.p, b)).then_some(v)
    })
}

fn reto(p: Ponto) -> Vertice {
    Vertice { p, bulge: 0.0 }
}

fn perto(a: Ponto, b: Ponto) -> bool {
    (a.x - b.x).hypot(a.y - b.y) <= 1e-6 * (1.0 + a.x.abs().max(a.y.abs()))
}

/// Centro, normal, eixo maior e razão: `c + M·cos t + (n × M)·razão·sen t`. O círculo sai em arcos exatos.
fn elipse(r: &Registro<'_>, t0: f64, t1: f64) -> Option<Vec<Vertice>> {
    let vetores: Vec<[f64; 3]> = r.iter().filter_map(|c| if let Campo::Vetor(v) = c { Some(*v) } else { None }).collect();
    let [c, n, m] = vetores[..] else { return None };
    let razao = r.iter().find_map(|c| if let Campo::Real(v) = c { Some(*v) } else { None })?;
    // Fora do plano do desenho não é uma região 2D.
    if n[2].abs() < 1.0 - 1e-6 || (t1 - t0).abs() > std::f64::consts::TAU + 1e-6 {
        return None;
    }
    let lado = n[2].signum();
    let ponto = |t: f64| {
        let (s, k) = t.sin_cos();
        Ponto::novo(c[0] + m[0] * k - lado * m[1] * razao * s, c[1] + m[1] * k + lado * m[0] * razao * s)
    };
    let circulo = (razao - 1.0).abs() < 1e-9;
    let passo = if circulo { std::f64::consts::FRAC_PI_2 } else { 4f64.to_radians() };
    let partes = (((t1 - t0).abs() / passo - 1e-9).ceil() as usize).max(1);
    let bulge = if circulo { lado * ((t1 - t0) / partes as f64 / 4.0).tan() } else { 0.0 };
    Some((0..=partes).map(|k| Vertice { p: ponto(t0 + (t1 - t0) * k as f64 / partes as f64), bulge: if k < partes { bulge } else { 0.0 } }).collect())
}

/// `nubs`/`nurbs`: grau, fecho, quantos nós, (nó, vezes)…, e os pontos de controle (com o peso, na `nurbs`). O ACIS conta
/// o primeiro e o último nó uma vez a menos que a B-spline comum.
fn nurbs(r: &Registro<'_>, t0: f64, t1: f64) -> Option<Vec<Vertice>> {
    let inicio = r.iter().position(|c| matches!(c, Campo::Nome(b"nubs" | b"nurbs")))?;
    let racional = matches!(r[inicio], Campo::Nome(b"nurbs"));
    let mut campos = r[inicio + 1..].iter();
    let inteiro = |campos: &mut std::slice::Iter<'_, Campo<'_>>| if let Some(Campo::Inteiro(n)) = campos.next() { usize::try_from(*n).ok() } else { None };
    let real = |campos: &mut std::slice::Iter<'_, Campo<'_>>| if let Some(Campo::Real(n)) = campos.next() { Some(*n) } else { None };
    let grau = inteiro(&mut campos).filter(|g| (1..=25).contains(g))?;
    inteiro(&mut campos)?;
    let quantos = inteiro(&mut campos).filter(|n| (2..=NOS_MAXIMOS).contains(n))?;
    let mut nos = Vec::new();
    for k in 0..quantos {
        let no = real(&mut campos)?;
        let vezes = inteiro(&mut campos)? + usize::from(k == 0) + usize::from(k + 1 == quantos);
        if nos.len() + vezes > NOS_MAXIMOS {
            return None;
        }
        nos.extend(std::iter::repeat_n(no, vezes));
    }
    let n = nos.len().checked_sub(grau + 1).filter(|n| *n > grau)?;
    let (mut controles, mut pesos) = (Vec::new(), Vec::new());
    for _ in 0..n {
        let (x, y, _z) = (real(&mut campos)?, real(&mut campos)?, real(&mut campos)?);
        controles.push(Ponto::novo(x, y));
        pesos.push(if racional { real(&mut campos)? } else { 1.0 });
    }
    let (u0, u1) = (nos[grau], nos[n]);
    let folga = 1e-6 * (1.0 + (u1 - u0).abs());
    if t0.min(t1) < u0 - folga || t0.max(t1) > u1 + folga {
        return None;
    }
    let amostras = (n * 12).clamp(16, 3000);
    Some((0..=amostras).map(|k| reto(de_boor(grau, &nos, &controles, &pesos, (t0 + (t1 - t0) * k as f64 / amostras as f64).clamp(u0, u1)))).collect())
}

fn inverter(v: Vec<Vertice>) -> Vec<Vertice> {
    let n = v.len();
    (0..n).rev().map(|i| Vertice { p: v[i].p, bulge: if i > 0 { -v[i - 1].bulge } else { 0.0 } }).collect()
}

/// Junta as arestas num contorno fechado, virando as que vêm ao contrário. Se não fecha, não é o contorno que se leu.
fn emendar(mut trechos: Vec<Vec<Vertice>>) -> Option<Vec<Vertice>> {
    if trechos.len() > 1 {
        let fim = trechos[0].last()?.p;
        let segundo = &trechos[1];
        if !perto(fim, segundo.first()?.p) && !perto(fim, segundo.last()?.p) {
            trechos[0] = inverter(std::mem::take(&mut trechos[0]));
        }
    }
    let mut saida: Vec<Vertice> = Vec::new();
    for t in trechos {
        let t = match saida.last() {
            Some(fim) if !perto(fim.p, t.first()?.p) => inverter(t),
            _ => t,
        };
        if let Some(fim) = saida.pop() {
            if !perto(fim.p, t.first()?.p) {
                return None;
            }
        }
        saida.extend(t);
    }
    let fim = saida.pop()?;
    (saida.len() >= 2 && perto(fim.p, saida[0].p)).then_some(saida)
}
