//! A máscara (`WIPEOUT`): cobre o que veio antes dela no quadro, e só isso.

use std::collections::BTreeSet;

use feathercad_core::documento::{AlinhaH, AlinhaV, Bloco, Camada, Documento, Espaco, Geometria, NovaEntidade, MASCARA};
use feathercad_core::edicao::escolher;
use feathercad_core::geom::{Ponto, Vertice};
use feathercad_core::quadro::{montar, montar_arrastando, montar_com_selecao, montar_deslocado, montar_fino_da_camada, area_de_corte};
use feathercad_core::vista::Vista;

fn p(x: f64, y: f64) -> Ponto {
    Ponto::novo(x, y)
}

fn linha(y: f64) -> Geometria {
    Geometria::Linha { a: p(-90.0, y), b: p(90.0, y) }
}

fn mascara(x0: f64, y0: f64, x1: f64, y1: f64) -> Geometria {
    let contorno = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| Vertice { p: p(x, y), bulge: 0.0 }).to_vec();
    Geometria::Hachura { contornos: vec![contorno], padrao: Vec::new(), nome: MASCARA.into() }
}

fn nova(camada: usize, geometria: Geometria) -> NovaEntidade {
    NovaEntidade { camada, cor: None, geometria, props: Default::default(), espaco: Default::default() }
}

fn doc(blocos: Vec<Bloco>, pecas: Vec<NovaEntidade>) -> Documento {
    Documento::de_partes_com_blocos(vec![Camada::nova("0", 0xFF_FF_FF), Camada::nova("A", 0xFF_00_00)], 0, blocos, pecas)
}

/// 1 px = 1 unidade; a tela vai de -100 a 100.
fn vista() -> Vista {
    Vista { centro: p(0.0, 0.0), escala: 1.0, largura: 200.0, altura: 200.0, rotacao_x: 0.0, rotacao_z: 0.0 }
}

/// Um corte: `[camada, segmentos, textos, preenchimentos, imagens]` e os pontos do primeiro laço.
type Corte = ([u32; 5], Vec<(f32, f32)>);

/// Quantos segmentos há e os cortes de um quadro sem textos, áreas cheias, fundo nem imagens.
fn ler(q: &[u8]) -> (u32, Vec<Corte>) {
    let u = |o: usize| u32::from_le_bytes(q[o..o + 4].try_into().unwrap());
    let f = |o: usize| f32::from_le_bytes(q[o..o + 4].try_into().unwrap());
    let n = u(12);
    let mut o = 16 + n as usize * 24;
    assert_eq!([u(o), u(o + 4), u(o + 8), u(o + 12), u(o + 16)], [0; 5]);
    o += 20;
    if o == q.len() {
        return (n, Vec::new());
    }
    let nk = u(o);
    o += 4;
    let cortes = (0..nk)
        .map(|_| {
            let contas = [0, 4, 8, 12, 16].map(|k| u(o + k));
            assert_eq!(u(o + 20), 1, "um laço");
            let nv = u(o + 24) as usize;
            let laco = (0..nv).map(|i| (f(o + 28 + i * 8), f(o + 32 + i * 8))).collect();
            o += 28 + nv * 8;
            (contas, laco)
        })
        .collect();
    assert_eq!(o, q.len());
    (n, cortes)
}

#[test]
fn o_corte_conta_o_que_veio_antes_e_sem_mascara_nao_ha_secao() {
    let d = doc(Vec::new(), vec![nova(0, linha(0.0)), nova(0, mascara(-50.0, -50.0, 50.0, 50.0)), nova(0, linha(10.0)), nova(0, linha(20.0))]);
    let (n, cortes) = ler(&montar(&d, &vista(), None, None, false));
    assert_eq!((n, cortes), (3, vec![([0, 1, 0, 0, 0], vec![(50.0, 150.0), (150.0, 150.0), (150.0, 50.0), (50.0, 50.0)])]));
    // Fora da tela, menor que um pixel, em camada desligada ou com a vista girada: não corta.
    let sem_corte = |d: &Documento, v: &Vista| assert_eq!(ler(&montar(d, v, None, None, false)).1, []);
    sem_corte(&doc(Vec::new(), vec![nova(0, linha(0.0)), nova(0, mascara(500.0, 0.0, 600.0, 50.0))]), &vista());
    sem_corte(&doc(Vec::new(), vec![nova(0, linha(0.0)), nova(0, mascara(0.0, 0.0, 50.0, 0.5))]), &vista());
    sem_corte(&d, &Vista { rotacao_x: 0.5, ..vista() });
    let desligada = vec![Camada::nova("0", 0xFF_FF_FF), Camada { ligada: false, ..Camada::nova("A", 0) }];
    sem_corte(&Documento::de_partes_com_blocos(desligada, 0, Vec::new(), vec![nova(0, linha(0.0)), nova(1, mascara(-50.0, -50.0, 50.0, 50.0))]), &vista());
}

#[test]
fn a_mascara_de_um_bloco_girado_e_escalado_cobre_no_lugar_certo() {
    let bloco = |nome: &str, base, g| Bloco { nome: nome.into(), base, entidades: vec![nova(0, g)] };
    let ins = |bloco, ponto, escala, rotacao| Geometria::Insercao { bloco, ponto, escala_x: escala, escala_y: escala, rotacao };
    // O retângulo de 20 x 10, ao dobro e em pé (90°), com o canto da base em (30, 0); e por dentro de outro bloco.
    let blocos = vec![bloco("M", p(5.0, 5.0), mascara(5.0, 5.0, 25.0, 15.0)), bloco("FORA", p(0.0, 0.0), ins(0, p(0.0, 0.0), 2.0, 90.0))];
    let certo = [(130.0, 100.0), (130.0, 60.0), (110.0, 60.0), (110.0, 100.0)];
    for g in [ins(0, p(30.0, 0.0), 2.0, 90.0), ins(1, p(30.0, 0.0), 1.0, 0.0)] {
        let d = doc(blocos.clone(), vec![nova(0, linha(0.0)), nova(0, g)]);
        let (_, cortes) = ler(&montar(&d, &vista(), None, None, false));
        assert_eq!(cortes[0].0[1], 1);
        assert!(cortes[0].1.iter().zip(certo).all(|(a, b)| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3), "{:?}", cortes[0].1);
        assert_eq!(d.blocos_com_mascara(), Some(vec![true, true]));
    }
    assert_eq!(doc(vec![bloco("L", p(0.0, 0.0), linha(0.0))], vec![nova(0, ins(0, p(0.0, 0.0), 1.0, 0.0))]).blocos_com_mascara(), None);
}

#[test]
fn de_longe_o_traco_miudo_de_cima_da_mascara_ainda_sai() {
    // Dois traços menores que um pixel no mesmo lugar: sem máscara só um sai; com ela no meio, os dois.
    let miudo = || nova(0, Geometria::Linha { a: p(10.2, 10.2), b: p(10.3, 10.3) });
    let quantos = |pecas| ler(&montar(&doc(Vec::new(), pecas), &vista(), None, None, false)).0;
    assert_eq!(quantos(vec![miudo(), miudo()]), 1);
    assert_eq!(quantos(vec![miudo(), nova(0, mascara(-50.0, -50.0, 50.0, 50.0)), miudo()]), 2);
}

#[test]
fn clicar_dentro_da_mascara_pega_o_objeto_de_cima_e_so_a_moldura_pega_a_mascara() {
    let d = doc(Vec::new(), vec![nova(0, linha(0.0)), nova(0, mascara(-50.0, -50.0, 50.0, 50.0)), nova(0, linha(10.0))]);
    let id = |i: usize| Some(d.entidades()[i].id);
    assert_eq!(escolher(&d, p(5.0, 10.5), 2.0), id(2));
    assert_eq!(escolher(&d, p(5.0, 30.0), 2.0), None, "o miolo não é dela");
    assert_eq!(escolher(&d, p(50.5, 30.0), 2.0), id(1));
}

#[test]
fn a_selecionada_mostra_a_moldura_e_a_arrastada_sai_do_quadro_de_baixo() {
    let d = doc(Vec::new(), vec![nova(0, linha(0.0)), nova(0, mascara(-50.0, -50.0, 50.0, 50.0))]);
    let selecao = BTreeSet::from([d.entidades()[1].id]);
    let (n, cortes) = ler(&montar_com_selecao(&d, &vista(), None, None, false, &selecao, 1));
    assert_eq!((n, cortes.len()), (1 + 4, 1), "os quatro lados, por cima do corte");
    assert_eq!(cortes[0].0[1], 1);
    let (n, cortes) = ler(&montar_arrastando(&d, &vista(), None, None, false, &selecao, 1, true, &Espaco::Modelo));
    assert_eq!((n, cortes.len()), (1, 0), "presa ao cursor, não cobre mais o lugar de onde saiu");
    let (_, cortes) = ler(&montar_deslocado(&d, &vista(), false, &selecao, 10.0, 0.0));
    assert_eq!((cortes[0].0[1], cortes[0].1[0]), (0, (60.0, 150.0)), "e cobre onde está");
}

#[test]
fn o_quadro_de_cada_camada_traz_os_cortes_de_todas() {
    let bloco = Bloco { nome: "M".into(), base: p(0.0, 0.0), entidades: vec![nova(0, linha(5.0)), nova(0, mascara(-50.0, -50.0, 50.0, 50.0))] };
    let ins = Geometria::Insercao { bloco: 0, ponto: p(0.0, 0.0), escala_x: 1.0, escala_y: 1.0, rotacao: 0.0 };
    let d = doc(vec![bloco], vec![nova(0, linha(0.0)), nova(1, ins), nova(0, linha(10.0))]);
    let v = vista();
    let da_camada = |c| ler(&montar_fino_da_camada(&d, &v, true, 0.1, c, (&Espaco::Modelo, area_de_corte(&v)), d.blocos_com_mascara().as_deref()));
    let ((n0, c0), (n1, c1)) = (da_camada(0), da_camada(1));
    assert_eq!((n0, c0[0].0), (2, [1, 1, 0, 0, 0]), "a máscara é da camada de quem insere o bloco");
    assert_eq!((n1, c1[0].0), (1, [1, 1, 0, 0, 0]));
    assert_eq!(c0[0].1, c1[0].1);
}

#[test]
fn texto_antes_e_depois_ficam_cada_um_no_seu_lado() {
    let texto = || nova(0, Geometria::Texto { ponto: p(0.0, 0.0), altura: 10.0, rotacao: 0.0, conteudo: "A".into(), h: AlinhaH::Esquerda, v: AlinhaV::Base });
    let q = montar(&doc(Vec::new(), vec![texto(), nova(0, mascara(-50.0, -50.0, 50.0, 50.0)), texto()]), &vista(), None, None, false);
    // O corte, com um laço de 4 pontos, é o fim do quadro.
    let corte = &q[q.len() - (5 * 4 + 4 + 4 + 4 * 8)..];
    let contas: Vec<u32> = corte[..20].chunks(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect();
    assert_eq!(contas, [0, 0, 1, 0, 0]);
}
