//! O dia a dia de quem vem do AutoCAD, só pelos comandos da ponte (o que a tela faz).

use feathercad_core::documento::Geometria;
use feathercad_core::geom::Ponto;
use feathercad_ponte::Ponte;
use serde_json::{json, Value};

fn chamar(p: &mut Ponte, comando: &str, corpo: Value) -> Value {
    let r = p.chamar(comando, corpo.to_string().as_bytes()).unwrap_or_else(|e| panic!("{comando}: {e}"));
    serde_json::from_slice(&r).unwrap_or(Value::Null)
}

fn novo() -> Ponte {
    let mut p = Ponte::default();
    let t: Value = serde_json::from_str(include_str!("../../feathercad/idiomas/comandos.pt-BR.json")).unwrap();
    let regional = json!({ "decimal": ",", "separador_de_coordenadas": ";", "casas": 2 });
    chamar(&mut p, "idioma_definir", json!({ "regional": regional, "comandos": t["comandos"], "opcoes": t["opcoes"] }));
    chamar(&mut p, "documento_novo", json!({ "unidade": "m" }));
    p
}

/// Digita cada pedaço e Enter; `|` separa (dois seguidos = Enter vazio). Devolve o último estado.
fn digitar(p: &mut Ponte, textos: &str) -> Value {
    textos.split('|').map(|t| chamar(p, "digitar", json!({ "texto": t }))).last().unwrap()
}

fn tecla(p: &mut Ponte, tecla: &str) -> Value {
    chamar(p, "atalho", json!({ "tecla": tecla }))["estado"].clone()
}

/// Clica no ponto do desenho (a vista tem 50 px por metro, com a origem no meio).
fn clicar(p: &mut Ponte, x: f64, y: f64, shift: bool) -> Value {
    let vista = json!({ "centro": { "x": 0.0, "y": 0.0 }, "escala": 50.0, "largura": 800.0, "altura": 600.0, "rotacao_x": 0.0, "rotacao_z": 0.0 });
    chamar(p, "clique", json!({ "vista": vista, "x": 400.0 + x * 50.0, "y": 300.0 - y * 50.0, "aditivo": shift }))
}

fn linhas(p: &mut Ponte) -> Vec<(Ponto, Ponto)> {
    let doc = p.documento_mut();
    doc.entidades().iter().filter_map(|e| if let Geometria::Linha { a, b } = &e.geometria { Some((*a, *b)) } else { None }).collect()
}

fn pt(x: f64, y: f64) -> Ponto {
    Ponto::novo(x, y)
}

#[test]
fn enter_repete_o_ultimo_comando() {
    let mut p = novo();
    assert_eq!(digitar(&mut p, "L|0;0|4;0|")["ferramenta"], "nenhuma");
    assert_eq!(digitar(&mut p, "")["ferramenta"], "linha");
}

#[test]
fn desfazer_dentro_da_polilinha_tira_so_o_ultimo_vertice() {
    let mut p = novo();
    digitar(&mut p, "L|9;9|8;8||PL|0;1|1;1|5;5");
    assert_eq!(tecla(&mut p, "Ctrl+Z")["ferramenta"], "polilinha");
    digitar(&mut p, "7;7|U|2;1|");
    assert_eq!(linhas(&mut p).len(), 1, "a linha de antes fica");
    let doc = p.documento_mut();
    let Geometria::Polilinha { vertices, .. } = &doc.entidades().last().unwrap().geometria else { panic!("sem polilinha") };
    assert_eq!(vertices.iter().map(|v| (v.p.x, v.p.y)).collect::<Vec<_>>(), [(0.0, 1.0), (1.0, 1.0), (2.0, 1.0)]);
}

#[test]
fn desfazer_dentro_da_linha_volta_ao_ponto_anterior() {
    let mut p = novo();
    digitar(&mut p, "L|0;0|4;0|4;3|U|9;9");
    assert_eq!(linhas(&mut p), [(pt(0.0, 0.0), pt(4.0, 0.0)), (pt(4.0, 0.0), pt(9.0, 9.0))]);
    tecla(&mut p, "Ctrl+Z");
    digitar(&mut p, "4;1");
    assert_eq!(linhas(&mut p)[1], (pt(4.0, 0.0), pt(4.0, 1.0)));
}

#[test]
fn c_fecha_a_linha_com_dois_trechos_e_com_um_ainda_e_circulo() {
    let mut p = novo();
    assert_eq!(digitar(&mut p, "L|0;0|4;0|4;3|C")["ferramenta"], "nenhuma");
    assert_eq!(linhas(&mut p)[2], (pt(4.0, 3.0), pt(0.0, 0.0)));
    assert_eq!(digitar(&mut p, "L|0;0|4;0|C")["ferramenta"], "circulo");
}

#[test]
fn em_selecione_os_objetos_o_clique_soma_e_shift_tira() {
    let mut p = novo();
    digitar(&mut p, "L|0;0|4;0||L|0;2|4;2||M");
    clicar(&mut p, 1.0, 0.0, false);
    assert_eq!(clicar(&mut p, 1.0, 2.0, false)["selecionados"], 2);
    assert_eq!(clicar(&mut p, 1.0, 2.0, false)["selecionados"], 2, "clicar de novo não tira");
    assert_eq!(clicar(&mut p, 1.0, 2.0, true)["selecionados"], 1);
    // A janela também soma.
    clicar(&mut p, -1.0, 1.5, false);
    assert_eq!(clicar(&mut p, 5.0, 2.5, false)["selecionados"], 2);
}

#[test]
fn escolher_objeto_usa_o_lugar_do_clique_e_nao_o_snap() {
    let mut p = novo();
    digitar(&mut p, "L|0;0|4;0|");
    assert_eq!(clicar(&mut p, 4.2, 0.0, false)["selecionados"], 0, "a 10 px da ponta é espaço vazio");
    chamar(&mut p, "cancelar", Value::Null);
    chamar(&mut p, "interruptor", json!({ "nome": "osnap", "ligado": false }));
    chamar(&mut p, "interruptor", json!({ "nome": "snap", "ligado": true }));
    digitar(&mut p, "L|1;1,004|3;1,004|");
    assert_eq!(clicar(&mut p, 2.0, 1.0, false)["selecionados"], 1);
}

#[test]
fn aparar_corta_o_lado_clicado_mesmo_perto_do_cruzamento() {
    let mut p = novo();
    digitar(&mut p, "L|-4;0|4;0||L|0;-3|0;3||PA");
    // A 8 px do cruzamento, sobre a horizontal, do lado direito.
    clicar(&mut p, 0.16, 0.0, false);
    assert!(linhas(&mut p).iter().any(|(a, b)| a.y == 0.0 && b.y == 0.0 && a.x.min(b.x) == -4.0 && a.x.max(b.x).abs() < 1e-9), "{:?}", linhas(&mut p));
}

#[test]
fn passo_do_f9_segue_a_unidade() {
    let mut p = novo();
    chamar(&mut p, "interruptor", json!({ "nome": "snap", "ligado": true }));
    digitar(&mut p, "L");
    clicar(&mut p, 1.02, 0.52, false);
    clicar(&mut p, 2.52, 0.52, false);
    let (a, b) = linhas(&mut p)[0];
    assert!((a.x - 1.02).abs() < 1e-6 && (b.x - 2.52).abs() < 1e-6, "{a:?} {b:?}: em metros o passo é de 1 cm");
}

#[test]
fn espaco_confirma_menos_onde_ele_faz_parte_do_texto() {
    let mut p = novo();
    assert_eq!(digitar(&mut p, "L")["espaco_confirma"], true);
    chamar(&mut p, "cancelar", Value::Null);
    assert_eq!(digitar(&mut p, "TX|0;0")["espaco_confirma"], true, "a altura é um número só");
    let textos = ["0,2", "0"];
    let mut e = Value::Null;
    for t in textos {
        e = digitar(&mut p, t);
        if e["espaco_confirma"] == false {
            break;
        }
    }
    assert_eq!(e["espaco_confirma"], false, "o texto tem espaços: {e}");
    let mut p = novo();
    digitar(&mut p, "L|0;0|1;0||MZ");
    clicar(&mut p, 0.5, 0.0, false);
    assert_eq!(digitar(&mut p, "")["espaco_confirma"], false, "linhas colunas espaço espaço");
}
