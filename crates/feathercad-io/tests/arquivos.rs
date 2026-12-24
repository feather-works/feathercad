use std::fs;
use std::path::Path;

use feathercad_core::documento::{AlinhaH, AlinhaV, Bloco, Camada, Documento, Geometria, NovaEntidade};
use feathercad_core::geom::{Ponto, Transf, Vertice};
use feathercad_io::aci::{aci_para_rgb, rgb_para_aci};
use feathercad_io::{abrir, gravar, Formato};

fn p(x: f64, y: f64) -> Ponto {
    Ponto::novo(x, y)
}

fn desenho() -> Documento {
    let mut d = Documento::de_partes(
        vec![
            Camada { ligada: true, ..Camada::nova("0", 0xFF_FF_FF) },
            Camada { ligada: false, ..Camada::nova("Paredes ção", 0xFF_00_00) },
        ],
        0,
        Vec::new(),
    );
    d.adicionar_linha(p(0.0, 0.0), p(10.5, -3.25));
    d.adicionar_linha(p(-1e-7, 1234567.891), p(2.0, 2.0));
    d
}

/// As linhas retas do desenho (a comparação das entidades curvas/texto tem testes próprios).
fn linhas(d: &Documento) -> Vec<(Ponto, Ponto)> {
    d.entidades().iter().filter_map(|e| match e.geometria {
        Geometria::Linha { a, b } => Some((a, b)),
        _ => None,
    }).collect()
}

fn geometrias(d: &Documento) -> Vec<Geometria> {
    d.entidades().iter().map(|e| e.geometria.clone()).collect()
}

/// Os dois desenhos têm os mesmos objetos (na mesma ordem, com as mesmas propriedades), camadas, blocos e unidade.
fn assert_mesmo_desenho(volta: &Documento, original: &Documento, quem: &str) {
    use feathercad_core::documento::Espaco;
    assert_eq!(volta.entidades().len(), original.entidades().len(), "{quem}");
    // O número do grupo é só um rótulo (muda se o arquivo tinha grupos vazios): vale quem está com quem.
    let com_grupos_em_ordem = |d: &Documento| {
        let mut numeros = Vec::new();
        let mut v = d.entidades().to_vec();
        for g in v.iter_mut().filter_map(|e| e.props.grupo.as_mut()) {
            let i = numeros.iter().position(|n| n == g).unwrap_or_else(|| {
                numeros.push(*g);
                numeros.len() - 1
            });
            *g = i as u32;
        }
        // O R12 não leva o nome do layout (e avisa): vale o que é de papel continuar de papel.
        if volta.layouts() != original.layouts() {
            v.iter_mut().filter(|e| e.espaco != Espaco::Modelo).for_each(|e| e.espaco = Espaco::Layout(String::new()));
        }
        v
    };
    for (v, o) in com_grupos_em_ordem(volta).iter().zip(&com_grupos_em_ordem(original)) {
        assert_eq!(v, o, "{quem}");
    }
    // O DXF exige a camada `0`: quem não a tinha volta com ela no fim.
    let (iguais, a_mais) = volta.camadas().split_at(original.camadas().len());
    assert_eq!(iguais, original.camadas(), "{quem}");
    assert!(a_mais.is_empty() || (a_mais.len() == 1 && a_mais[0].nome == "0"), "{quem}: {a_mais:?}");
    assert_eq!(volta.camada_atual(), original.camada_atual(), "{quem}");
    assert_eq!(volta.blocos(), original.blocos(), "{quem}");
    assert_eq!(volta.unidade(), original.unidade(), "{quem}");
}

#[test]
fn ida_e_volta_no_dxf_guarda_linhas_camadas_e_visibilidade() {
    let d = desenho();
    let g = gravar(&d, Formato::Dxf).unwrap();
    assert!(g.avisos.is_empty());
    let texto = String::from_utf8(g.bytes.clone()).unwrap();
    assert!(texto.contains("AC1018") && texto.ends_with("EOF\n"));
    assert!(texto.contains("Paredes \\U+00E7\\U+00E3o"), "acento vira \\U+ para valer em qualquer versão");
    let a = abrir(&g.bytes).unwrap();
    assert_eq!(a.versao_dxf.as_deref(), Some("AC1018"));
    assert_eq!(linhas(&a.doc), linhas(&d));
    let nomes: Vec<_> = a.doc.camadas().iter().map(|c| (c.nome.as_str(), c.cor, c.ligada)).collect();
    assert_eq!(nomes, [("0", 0xFF_FF_FF, true), ("Paredes ção", 0xFF_00_00, false)]);
    assert!(!a.doc.sujo(), "documento aberto nasce limpo");
}

#[test]
fn ida_e_volta_no_fcdz_e_um_zip_com_manifesto() {
    let d = desenho();
    let g = gravar(&d, Formato::Fcdz).unwrap();
    assert!(g.bytes.starts_with(b"PK"));
    let a = abrir(&g.bytes).unwrap();
    assert_eq!(linhas(&a.doc), linhas(&d));
    assert_eq!(a.doc.camadas().len(), 2);
    assert_eq!(a.doc.camadas()[1].nome, "Paredes ção");
}

#[test]
fn cor_rgb_fora_da_tabela_aci_fica_no_dxf_e_vira_aviso_no_r12() {
    let mut d = Documento::default();
    let id = d.adicionar_linha(p(0.0, 0.0), p(1.0, 1.0));
    assert_eq!(id, 1);
    let mut d2 = Documento::de_partes(d.camadas().to_vec(), 0, Vec::new());
    d2.adicionar_linha(p(0.0, 0.0), p(1.0, 1.0));
    let g = gravar(&d2, Formato::Dxf).unwrap();
    assert!(g.avisos.is_empty(), "branco é ACI 7: nada a avisar");
    let d3 = Documento::de_partes(vec![Camada { ligada: true, ..Camada::nova("0", 0x12_34_56) }], 0, Vec::new());
    let g = gravar(&d3, Formato::Dxf).unwrap();
    assert!(g.avisos.is_empty());
    assert_eq!(abrir(&g.bytes).unwrap().doc.camadas(), d3.camadas(), "o DXF novo guarda a cor exata");
    let g = gravar(&d3, Formato::DxfR12).unwrap();
    assert_eq!(g.avisos.len(), 1);
    assert_eq!(g.avisos[0].chave, "aviso.corAproximada");
}

#[test]
fn tabela_aci_confere_com_os_valores_conhecidos() {
    assert_eq!(aci_para_rgb(1), 0xFF0000);
    assert_eq!(aci_para_rgb(3), 0x00FF00);
    assert_eq!(aci_para_rgb(10), 0xFF0000);
    assert_eq!(aci_para_rgb(11), 0xFF7F7F);
    assert_eq!(aci_para_rgb(12), 0xCC0000);
    assert_eq!(aci_para_rgb(14), 0x990000);
    assert_eq!(aci_para_rgb(16), 0x7F0000);
    assert_eq!(aci_para_rgb(18), 0x4C0000);
    assert_eq!(aci_para_rgb(250), 0x333333);
    assert_eq!(aci_para_rgb(255), 0xFFFFFF);
    for i in 1..=255u16 {
        assert_eq!(aci_para_rgb(rgb_para_aci(aci_para_rgb(i))), aci_para_rgb(i), "ACI {i} ida e volta");
    }
}

#[test]
fn le_dxf_a_moda_antiga_sem_confiar_na_ordem_nem_em_contagem() {
    let dxf = "999\ncomentário\n0\nSECTION\n2\nENTITIES\n0\nLINE\n11\n5\n21\n6\n10\n1\n20\n2\n8\nParede\n62\n1\n0\nSPLINE\n8\n0\n10\n0\n20\n0\n40\n3\n0\nLINE\n8\nX\n10\n0\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    assert_eq!(linhas(&a.doc), [(p(1.0, 2.0), p(5.0, 6.0))], "a ordem das tags não importa; a LINE incompleta não entra");
    assert_eq!(a.doc.entidades()[0].cor, Some(0xFF0000));
    assert_eq!(a.doc.camadas().iter().map(|c| c.nome.as_str()).collect::<Vec<_>>(), ["Parede"], "a LINE incompleta não cria camada");
    let tipos = &a.avisos[0].vars["tipos"];
    assert!(tipos.contains("1 SPLINE") && tipos.contains("1 LINE (incompleta)"), "{tipos}");
    assert_eq!(a.avisos[0].vars["n"], "2");
}

#[test]
fn camada_desligada_congelada_e_layer_sem_distincao_de_caixa() {
    let dxf = "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n0\nLAYER\n2\nAlvenaria\n70\n0\n62\n-5\n0\nLAYER\n2\nGelo\n70\n1\n62\n3\n0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nALVENARIA\n10\n0\n20\n0\n11\n1\n21\n1\n420\n255\n0\nENDSEC\n0\nEOF";
    let a = abrir(dxf.as_bytes()).unwrap();
    let c = a.doc.camadas();
    assert_eq!((c.len(), c[0].ligada, c[0].cor, c[1].ligada, c[1].congelada), (2, false, aci_para_rgb(5), true, true), "congelada agora é propriedade própria (a lâmpada continua acesa)");
    assert_eq!(a.doc.entidades()[0].camada, 0, "ALVENARIA e Alvenaria são a mesma camada");
    assert_eq!(a.doc.entidades()[0].cor, Some(0x0000FF), "a cor verdadeira (420) vale");
}

#[test]
fn camadas_criadas_antes_da_tabela_atualizam_cor_e_ligada() {
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nTRILHOS\n10\n0\n20\n0\n11\n1\n21\n1\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n0\nLAYER\n2\nTRILHOS\n62\n1\n0\nENDTAB\n0\nENDSEC\n0\nEOF";
    let a = abrir(dxf.as_bytes()).unwrap();
    let c = a.doc.camadas();
    assert_eq!(c[0].nome, "TRILHOS");
    assert_eq!(c[0].cor, 0xFF0000, "a cor da camada é atualizada mesmo se criada antes da tabela LAYER");
}

#[test]
fn espaco_do_papel_entra_no_layout_e_vertices_nao_viram_lixo() {
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nLINE\n67\n1\n8\n0\n10\n0\n20\n0\n11\n1\n21\n1\n0\nPOLYLINE\n8\n0\n0\nVERTEX\n10\n0\n20\n0\n0\nVERTEX\n10\n1\n20\n1\n0\nSEQEND\n0\nXLINE\n8\n0\n10\n0\n20\n0\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    assert_eq!(a.doc.entidades().len(), 2, "a linha do papel e a polilinha entram");
    assert!(matches!(a.doc.entidades()[0].espaco, feathercad_core::documento::Espaco::Layout(_)));
    assert_eq!(a.doc.entidades()[1].espaco, feathercad_core::documento::Espaco::Modelo);
}

#[test]
fn arquivo_ruim_da_erro_em_portugues_e_nunca_panico() {
    assert!(abrir(b"AutoCAD Binary DXF\r\n\x1a\0").unwrap_err().contains("binário"));
    assert!(abrir(b"isto nao e dxf\nnada\n").unwrap_err().contains("linha 1"));
    assert!(abrir(b"").unwrap_err().contains("não parece um DXF"));
    assert!(abrir(b"0\nSECTION\n2\n").is_err() || abrir(b"0\nSECTION\n2\n").is_ok());
    assert!(abrir(b"PK\x03\x04lixo").unwrap_err().contains(".fcdz"));
    assert!(abrir(&[0xFF, 0xFE, 0x00, 0x01]).is_err());
}

#[test]
fn le_latin1_das_versoes_antigas_e_utf8_das_novas() {
    let mut antigo = b"0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n0\nLAYER\n2\nCal".to_vec();
    antigo.extend_from_slice(&[0xE7, 0xE3, b'o']); // "ção" em Latin-1
    antigo.extend_from_slice(b"\n62\n2\n0\nENDTAB\n0\nENDSEC\n0\nEOF\n");
    assert_eq!(abrir(&antigo).unwrap().doc.camadas()[0].nome, "Calção");
    let novo = "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n0\nLAYER\n2\nCalção\n62\n2\n0\nENDTAB\n0\nENDSEC\n0\nEOF\n";
    assert_eq!(abrir(novo.as_bytes()).unwrap().doc.camadas()[0].nome, "Calção");
}

/// Abre TODAS as amostras reais (ezdxf e de terceiros): nenhuma pode dar pânico, e as
/// que abrem têm que abrir com pelo menos uma camada.
#[test]
fn corpus_de_amostras_abre_sem_panico() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testes");
    let mut abertas = 0;
    let mut total = 0;
    for pasta in ["amostras", "amostras-terceiros"] {
        for f in fs::read_dir(raiz.join(pasta)).unwrap().flatten() {
            if f.path().extension().and_then(|e| e.to_str()) != Some("dxf") {
                continue;
            }
            total += 1;
            let bytes = fs::read(f.path()).unwrap();
            match abrir(&bytes) {
                Ok(a) => {
                    abertas += 1;
                    assert!(!a.doc.camadas().is_empty());
                    // O DXF novo guarda tudo, igual: objetos, propriedades, camadas e blocos.
                    let g = gravar(&a.doc, Formato::Dxf).unwrap();
                    // (Um dos arquivos tem uma espessura que o DXF não aceita, 0,10 mm: troca, e avisa.)
                    if chaves(&g.avisos) == ["aviso.espessuraAproximada"] {
                        assert_eq!(geometrias(&abrir(&g.bytes).unwrap().doc), geometrias(&a.doc));
                    } else {
                        assert_mesmo_desenho(&abrir(&g.bytes).unwrap().doc, &a.doc, &format!("{:?}", f.path()));
                    }
                    let g = gravar(&a.doc, Formato::DxfR12).unwrap();
                    let (antes, depois) = (linhas(&a.doc), linhas(&abrir(&g.bytes).unwrap().doc));
                    if a.doc.entidades().iter().any(|e| matches!(e.geometria, Geometria::Hachura { .. })) {
                        // No R12 a hachura de padrão volta como linhas: as originais continuam todas lá.
                        assert!(antes.iter().all(|l| depois.contains(l)), "{:?}", f.path());
                    } else {
                        assert_eq!(depois, antes, "{:?}", f.path());
                    }
                    // O `.fcdz` guarda tudo, igual.
                    let z = gravar(&a.doc, Formato::Fcdz).unwrap();
                    let volta = abrir(&z.bytes).unwrap().doc;
                    assert_eq!(geometrias(&volta), geometrias(&a.doc), "{:?}", f.path());
                    assert_eq!(volta.blocos(), a.doc.blocos(), "{:?}", f.path());
                }
                Err(e) => panic!("{:?} não abriu: {e}", f.path()),
            }
        }
    }
    assert!(total >= 40, "achou só {total} amostras");
    assert_eq!(abertas, total, "todo DXF do corpus tem que abrir");
    println!("corpus: {abertas} de {total} abriram");
}

#[test]
fn formatos_e_extensoes() {
    assert_eq!(Formato::da_extensao("DXF"), Some(Formato::Dxf));
    assert_eq!(Formato::da_extensao("fcdz"), Some(Formato::Fcdz));
    assert_eq!(Formato::da_extensao("dwg"), None);
    assert_eq!(Formato::Fcdz.extensao(), "fcdz");
}

// ---------- página inicial ----------

use feathercad_io::inicio::{listar_pasta, recentes_existentes, Preferencias};

fn pasta_de_teste(nome: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("feathercad-teste-{}-{nome}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn recentes_sem_repetir_no_topo_e_com_teto() {
    let mut p = Preferencias::default();
    p.adicionar_recente("/a.dxf", 1);
    p.adicionar_recente("/b.dxf", 2);
    p.adicionar_recente("/a.dxf", 3);
    assert_eq!(p.recentes.iter().map(|r| r.caminho.as_str()).collect::<Vec<_>>(), ["/a.dxf", "/b.dxf"]);
    assert_eq!(p.recentes[0].em_ms, 3);
    for i in 0..100 {
        p.adicionar_recente(&format!("/x{i}.dxf"), i);
    }
    assert_eq!(p.recentes.len(), 30);
    p.remover_recente("/x99.dxf");
    assert_eq!(p.recentes.len(), 29);
}

#[test]
fn preferencias_gravam_atomico_e_arquivo_ruim_vira_vazio() {
    let d = pasta_de_teste("prefs");
    let arq = d.join("sub").join("inicio.json");
    let mut p = Preferencias::default();
    p.adicionar_projeto("/projetos/casa");
    p.adicionar_projeto("/projetos/casa");
    p.adicionar_recente("/a.dxf", 5);
    p.gravar(&arq).unwrap();
    assert!(!arq.with_extension("parcial").exists());
    assert_eq!(Preferencias::carregar(&arq), p);
    assert_eq!(p.projetos.len(), 1);
    fs::write(&arq, b"{ lixo").unwrap();
    assert_eq!(Preferencias::carregar(&arq), Preferencias::default());
    assert_eq!(Preferencias::carregar(&d.join("nao-existe.json")), Preferencias::default());
    p.remover_projeto("/projetos/casa");
    assert!(p.projetos.is_empty());
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn lista_pasta_so_com_desenhos_do_app_e_o_mais_novo_primeiro() {
    let d = pasta_de_teste("lista");
    let bytes = gravar(&desenho(), Formato::Dxf).unwrap().bytes;
    fs::write(d.join("planta.dxf"), &bytes).unwrap();
    fs::write(d.join("Corte.FCDZ"), gravar(&desenho(), Formato::Fcdz).unwrap().bytes).unwrap();
    fs::write(d.join("notas.txt"), b"x").unwrap();
    fs::write(d.join("desenho.dwg"), b"x").unwrap();
    fs::create_dir(d.join("subpasta.dxf")).unwrap();
    let itens = listar_pasta(&d).unwrap();
    let mut nomes: Vec<_> = itens.iter().map(|i| (i.nome.as_str(), i.tipo)).collect();
    nomes.sort();
    assert_eq!(nomes, [("Corte.FCDZ", "fcdz"), ("planta.dxf", "dxf")], "só .dxf e .fcdz, sem pasta nem outros formatos");
    assert!(itens.iter().all(|i| i.modificado_ms > 0 && i.pasta == d.to_string_lossy()));
    assert!(listar_pasta(&d.join("nada")).unwrap_err().contains("Não consegui abrir a pasta"));
    let mut p = Preferencias::default();
    p.adicionar_recente(&d.join("planta.dxf").to_string_lossy(), 9);
    p.adicionar_recente(&d.join("sumiu.dxf").to_string_lossy(), 10);
    let vivos = recentes_existentes(&p);
    assert_eq!(vivos.len(), 1, "o que sumiu do disco não aparece");
    assert_eq!(vivos[0].1, 9);
    let _ = fs::remove_dir_all(&d);
}

// ---------- polilinha e texto ----------

fn v(x: f64, y: f64, bulge: f64) -> Vertice {
    Vertice { p: p(x, y), bulge }
}

fn com_polilinha_e_texto() -> Documento {
    let mut d = Documento::default();
    d.adicionar_linha(p(0.0, 0.0), p(1.0, 1.0));
    d.adicionar_polilinha(vec![v(0.0, 0.0, 0.0), v(10.0, 0.0, 0.5), v(10.0, 10.0, -1.0), v(0.0, 10.0, 0.0)], true);
    d.adicionar_polilinha(vec![v(-5.0, -5.0, 0.0), v(-1.0, -2.5, 0.0)], false);
    d
}

#[test]
fn polilinha_com_bulge_ida_e_volta_no_dxf_e_no_fcdz() {
    let d = com_polilinha_e_texto();
    for formato in [Formato::Dxf, Formato::DxfR12, Formato::Fcdz] {
        let g = gravar(&d, formato).unwrap();
        let a = abrir(&g.bytes).unwrap();
        assert_eq!(geometrias(&a.doc), geometrias(&d), "{formato:?}");
        assert!(a.avisos.is_empty(), "{formato:?}: {:?}", a.avisos);
    }
    let texto = String::from_utf8(gravar(&d, Formato::DxfR12).unwrap().bytes).unwrap();
    assert!(texto.contains("POLYLINE") && texto.contains("VERTEX") && texto.contains("SEQEND"), "R12 grava POLYLINE+VERTEX+SEQEND");
    assert!(!texto.contains("LWPOLYLINE"));
}

#[test]
fn le_lwpolilinha_com_bulge_e_fechada() {
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\nParedes\n90\n3\n70\n1\n10\n0\n20\n0\n10\n10\n20\n0\n42\n0.5\n43\n0\n10\n10\n20\n5\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    assert!(a.avisos.is_empty());
    assert_eq!(geometrias(&a.doc), [Geometria::Polilinha { vertices: vec![v(0.0, 0.0, 0.0), v(10.0, 0.0, 0.5), v(10.0, 5.0, 0.0)], fechada: true }]);
}

#[test]
fn le_polilinha_pesada_do_r12_e_pula_vertice_de_controle_e_le_a_3d() {
    let dxf = "0\nSECTION\n2\nENTITIES\n\
0\nPOLYLINE\n8\n0\n66\n1\n70\n0\n0\nVERTEX\n8\n0\n10\n0\n20\n0\n0\nVERTEX\n8\n0\n10\n5\n20\n0\n42\n1\n0\nVERTEX\n8\n0\n10\n99\n20\n99\n70\n16\n0\nVERTEX\n8\n0\n10\n5\n20\n5\n0\nSEQEND\n8\n0\n\
0\nPOLYLINE\n8\n0\n66\n1\n70\n8\n0\nVERTEX\n8\n0\n10\n0\n20\n0\n30\n1\n0\nVERTEX\n8\n0\n10\n1\n20\n1\n30\n2\n0\nSEQEND\n8\n0\n\
0\nLINE\n8\n0\n10\n0\n20\n0\n11\n1\n21\n1\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    assert_eq!(geometrias(&a.doc).len(), 3, "a 2D, a 3D (com o Z, como as curvas de nível que o app grava) e a linha");
    assert_eq!(geometrias(&a.doc)[0], Geometria::Polilinha { vertices: vec![v(0.0, 0.0, 0.0), v(5.0, 0.0, 1.0), v(5.0, 5.0, 0.0)], fechada: false });
    let Geometria::Polilinha { vertices, .. } = &geometrias(&a.doc)[1] else { panic!("a 3D vira polilinha") };
    assert_eq!((vertices[0].p.z, vertices[1].p.z), (1.0, 2.0));
    assert!(a.avisos.is_empty(), "vértice e seqend não contam como entidade");
}

#[test]
fn le_texto_com_codigos_percentuais_alinhamento_e_giro() {
    let dxf = "0\nSECTION\n2\nENTITIES\n\
0\nTEXT\n8\n0\n10\n1\n20\n2\n40\n2.5\n1\nDi%%c 30%%d %%p2 %%%%\n50\n90\n\
0\nTEXT\n8\n0\n10\n0\n20\n0\n40\n1\n1\nCentro\n72\n1\n73\n2\n11\n7\n21\n8\n\
0\nTEXT\n8\n0\n10\n0\n20\n0\n40\n0\n1\nsem altura\n\
0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    let g = geometrias(&a.doc);
    assert_eq!(g[0], Geometria::Texto { ponto: p(1.0, 2.0), altura: 2.5, rotacao: 90.0, conteudo: "DiØ 30° ±2 %%".into(), h: AlinhaH::Esquerda, v: AlinhaV::Base });
    assert_eq!(g[1], Geometria::Texto { ponto: p(7.0, 8.0), altura: 1.0, rotacao: 0.0, conteudo: "Centro".into(), h: AlinhaH::Centro, v: AlinhaV::Meio }, "com alinhamento, o ponto é o 11/21");
    assert_eq!(g.len(), 2);
    assert!(a.avisos[0].vars["tipos"].contains("1 TEXT (incompleta)"), "texto sem altura não desenha");
}

#[test]
fn texto_ida_e_volta_com_acento_alinhamento_e_giro() {
    let mut d = Documento::default();
    let de = |conteudo: &str, h, v, rot| Geometria::Texto { ponto: p(3.0, 4.0), altura: 2.0, rotacao: rot, conteudo: conteudo.into(), h, v };
    let lista = [de("Cozinha ção x^2 + x^I", AlinhaH::Esquerda, AlinhaV::Base, 0.0), de("Sala", AlinhaH::Centro, AlinhaV::Meio, 45.0), de("Ø12", AlinhaH::Direita, AlinhaV::Topo, 0.0), de("baixo", AlinhaH::Esquerda, AlinhaV::Baixo, 0.0)];
    let novo = Documento::de_partes(d.camadas().to_vec(), 0, lista.iter().cloned().map(|geometria| feathercad_core::documento::NovaEntidade { camada: 0, cor: Some(0xFF0000), geometria, props: Default::default(), espaco: feathercad_core::documento::Espaco::Modelo }).collect());
    d = novo;
    for formato in [Formato::Dxf, Formato::DxfR12, Formato::Fcdz] {
        let a = abrir(&gravar(&d, formato).unwrap().bytes).unwrap();
        assert_eq!(geometrias(&a.doc), lista, "{formato:?}");
        assert_eq!(a.doc.entidades()[1].cor, Some(0xFF0000));
    }
}

#[test]
fn vp4_abre_a_polilinha_e_o_texto_incluindo_papel() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testes/amostras/VP4.dxf");
    let a = abrir(&fs::read(raiz).unwrap()).unwrap();
    let g = geometrias(&a.doc);
    assert!(g.iter().any(|g| matches!(g, Geometria::Polilinha { .. })), "a LWPOLYLINE do VP4 entrou");
    assert!(g.iter().filter(|g| matches!(g, Geometria::Texto { .. })).count() >= 1, "os TEXT do VP4 entraram");
}

// ---------- círculo e arco ----------

#[test]
fn circulo_e_arco_ida_e_volta_no_dxf_e_no_fcdz() {
    let d = Documento::de_partes(
        vec![Camada { ligada: true, ..Camada::nova("0", 0xFF_FF_FF) }],
        0,
        vec![
            feathercad_core::documento::NovaEntidade { camada: 0, cor: None, geometria: Geometria::Circulo { centro: p(1.5, -2.0), raio: 3.25 }, props: Default::default(), espaco: feathercad_core::documento::Espaco::Modelo },
            feathercad_core::documento::NovaEntidade { camada: 0, cor: Some(0x00FF00), geometria: Geometria::Arco { centro: p(0.0, 0.0), raio: 10.0, inicio: 300.0, fim: 45.0 }, props: Default::default(), espaco: feathercad_core::documento::Espaco::Modelo },
        ],
    );
    for formato in [Formato::Dxf, Formato::DxfR12, Formato::Fcdz] {
        let a = abrir(&gravar(&d, formato).unwrap().bytes).unwrap();
        assert_eq!(geometrias(&a.doc), geometrias(&d), "{formato:?}");
        assert!(a.avisos.is_empty());
    }
}

#[test]
fn le_circulo_e_arco_e_espelha_quando_a_extrusao_aponta_para_baixo() {
    let dxf = "0\nSECTION\n2\nENTITIES\n\
0\nCIRCLE\n8\n0\n10\n5\n20\n1\n40\n2\n\
0\nCIRCLE\n8\n0\n10\n5\n20\n1\n40\n2\n230\n-1\n\
0\nARC\n8\n0\n10\n0\n20\n0\n40\n4\n50\n0\n51\n90\n230\n-1\n\
0\nCIRCLE\n8\n0\n10\n0\n20\n0\n40\n0\n\
0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    let g = geometrias(&a.doc);
    assert_eq!(g[0], Geometria::Circulo { centro: p(5.0, 1.0), raio: 2.0 });
    assert_eq!(g[1], Geometria::Circulo { centro: p(-5.0, 1.0), raio: 2.0 }, "extrusão -Z espelha o X");
    assert_eq!(g[2], Geometria::Arco { centro: p(-0.0, 0.0), raio: 4.0, inicio: 90.0, fim: 180.0 }, "de 0→90 vira 90→180 espelhado");
    assert_eq!(g.len(), 3);
    assert_eq!(a.avisos[0].vars["tipos"], "1 CIRCLE (incompleta)", "raio zero não desenha");
}

#[test]
fn corpus_nao_avisa_mais_circulo_nem_arco() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testes");
    for pasta in ["amostras", "amostras-terceiros"] {
        for f in fs::read_dir(raiz.join(pasta)).unwrap().flatten() {
            if f.path().extension().and_then(|e| e.to_str()) != Some("dxf") {
                continue;
            }
            if let Ok(a) = abrir(&fs::read(f.path()).unwrap()) {
                for m in &a.avisos {
                    let tipos = m.vars.get("tipos").cloned().unwrap_or_default();
                    for item in tipos.split(", ") {
                        let nome = item.split_once(' ').map_or("", |(_, n)| n);
                        assert!(nome != "CIRCLE" && nome != "ARC", "{:?}: {tipos}", f.path());
                    }
                }
            }
        }
    }
}

// ---------- blocos (INSERT) ----------

fn nova(geometria: Geometria) -> NovaEntidade {
    NovaEntidade { camada: 0, cor: None, geometria, props: Default::default(), espaco: feathercad_core::documento::Espaco::Modelo }
}

/// "porta" (uma linha) dentro de "sala" (uma linha + a porta inserida), e a sala inserida duas vezes.
fn com_blocos() -> Documento {
    let ins = |bloco, x, sx, giro| Geometria::Insercao { bloco, ponto: p(x, 0.0), escala_x: sx, escala_y: 1.0, rotacao: giro };
    let blocos = vec![
        Bloco { nome: "sala".into(), base: p(1.0, 1.0), entidades: vec![nova(Geometria::Linha { a: p(0.0, 0.0), b: p(4.0, 0.0) }), nova(ins(1, 2.0, 1.0, 0.0))] },
        Bloco { nome: "porta".into(), base: p(0.0, 0.0), entidades: vec![nova(Geometria::Linha { a: p(0.0, 0.0), b: p(0.0, 1.0) })] },
    ];
    Documento::de_partes_com_blocos(Vec::new(), 0, blocos, vec![nova(ins(0, 10.0, 1.0, 0.0)), nova(ins(0, 20.0, -2.0, 90.0))])
}

#[test]
fn bloco_aninhado_ida_e_volta_no_dxf_e_no_fcdz() {
    let d = com_blocos();
    for formato in [Formato::Dxf, Formato::DxfR12, Formato::Fcdz] {
        let g = gravar(&d, formato).unwrap();
        let a = abrir(&g.bytes).unwrap();
        assert_eq!(a.doc.blocos(), d.blocos(), "{formato:?}");
        assert_eq!(geometrias(&a.doc), geometrias(&d), "{formato:?}");
        assert!(a.avisos.is_empty(), "{:?}", a.avisos);
    }
}

#[test]
fn cota_do_app_e_um_bloco_anonimo_que_volta_igual_no_dxf_e_no_fcdz() {
    let mut d = Documento::default();
    let formas = feathercad_core::anotacao::cota_linear(p(0.0, 0.0), p(10.0, 0.0), p(5.0, 4.0), 1.0, &Default::default()).unwrap();
    d.adicionar_cota(formas, p(0.0, 0.0)).unwrap();
    for formato in [Formato::Dxf, Formato::DxfR12, Formato::Fcdz] {
        let g = gravar(&d, formato).unwrap();
        let a = abrir(&g.bytes).unwrap();
        assert_eq!(a.doc.entidades().len(), 1, "{formato:?}: continua um objeto só");
        assert_eq!(a.doc.blocos()[0].nome, "*D1", "{formato:?}");
        assert_eq!(a.doc.blocos().len(), d.blocos().len(), "{formato:?}");
        assert_eq!(a.doc.blocos()[0].entidades.len(), d.blocos()[0].entidades.len(), "{formato:?}");
        assert!(a.avisos.is_empty(), "{formato:?}: {:?}", a.avisos);
    }
}

#[test]
fn insert_de_bloco_inexistente_e_dimension_sem_bloco_viram_aviso() {
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nINSERT\n8\n0\n2\nfantasma\n10\n0\n20\n0\n0\nDIMENSION\n8\n0\n2\n*D1\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    assert!(a.doc.entidades().is_empty());
    let tipos = &a.avisos[0].vars["tipos"];
    assert!(tipos.contains("INSERT (bloco inexistente)") && tipos.contains("DIMENSION"), "{tipos}");
}

#[test]
fn dimension_mostra_o_bloco_anonimo_e_ignorado_dentro_de_bloco_avisa_a_parte() {
    let dxf = "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n8\n0\n2\n*D1\n10\n0\n20\n0\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n5\n21\n0\n0\nHATCH\n8\n0\n0\nENDBLK\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nDIMENSION\n8\n0\n2\n*D1\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    assert_eq!(a.doc.blocos().len(), 1);
    assert!(matches!(a.doc.entidades()[0].geometria, Geometria::Insercao { bloco: 0, escala_x, .. } if escala_x == 1.0));
    assert_eq!(chaves(&a.avisos), ["aviso.dentroDeBlocos", "aviso.convertidos"]);
}

#[test]
fn bloco_que_se_insere_em_si_mesmo_nao_trava() {
    let dxf = "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n8\n0\n2\nA\n10\n0\n20\n0\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n1\n21\n0\n0\nINSERT\n8\n0\n2\nA\n10\n1\n20\n0\n0\nENDBLK\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nINSERT\n8\n0\n2\nA\n10\n0\n20\n0\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    assert!(a.doc.caixa().is_some());
    let g = gravar(&a.doc, Formato::Dxf).unwrap();
    assert!(abrir(&g.bytes).is_ok());
}

#[test]
fn corpus_nao_avisa_mais_insert() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testes");
    for pasta in ["amostras", "amostras-terceiros"] {
        for f in fs::read_dir(raiz.join(pasta)).unwrap().flatten() {
            if f.path().extension().and_then(|e| e.to_str()) != Some("dxf") {
                continue;
            }
            if let Ok(a) = abrir(&fs::read(f.path()).unwrap()) {
                for m in &a.avisos {
                    let tipos = m.vars.get("tipos").cloned().unwrap_or_default();
                    assert!(!tipos.contains("INSERT ") || tipos.contains("INSERT ("), "{:?}: {tipos}", f.path());
                }
            }
        }
    }
}

#[test]
fn attrib_visivel_vira_texto_e_o_invisivel_fica_de_fora_com_aviso() {
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nATTRIB\n8\n0\n10\n1\n20\n2\n40\n0.5\n1\nP-101\n0\nATTRIB\n8\n0\n70\n1\n10\n1\n20\n2\n40\n0.5\n1\noculto\n0\nSEQEND\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    assert_eq!(a.doc.entidades().len(), 1);
    assert!(matches!(&a.doc.entidades()[0].geometria, Geometria::Texto { conteudo, .. } if conteudo == "P-101"));
    assert_eq!(chaves(&a.avisos), ["aviso.atributoSolto"]);
}

#[test]
fn mtext_vira_uma_linha_de_texto_por_paragrafo_sem_codigos_de_formatacao() {
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nMTEXT\n8\n0\n10\n5\n20\n10\n40\n2\n71\n1\n3\n{\\fArial|b1;Sala\n1\n \\C1;de estar}\\Pa\\S1/2;m\\P\\Pfim\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    let t: Vec<_> = a.doc.entidades().iter().map(|e| match &e.geometria {
        Geometria::Texto { ponto, conteudo, v, .. } => (conteudo.clone(), *ponto, *v),
        g => panic!("{g:?}"),
    }).collect();
    assert_eq!(t.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["Sala de estar", "a1/2m", "fim"]);
    assert!(t.iter().all(|x| x.2 == AlinhaV::Topo));
    // Linhas descem em passos de 5/3 da altura; a linha em branco (i = 2) consome o seu espaço.
    assert!((t[0].1.y - 10.0).abs() < 1e-9 && (t[1].1.y - (10.0 - 2.0 * 5.0 / 3.0)).abs() < 1e-9 && (t[2].1.y - (10.0 - 6.0 * 5.0 / 3.0)).abs() < 1e-9, "{t:?}");
    assert_eq!(chaves(&a.avisos), ["aviso.convertidos"]);
}

/// O objeto embutido do AutoCAD 2018+ (`101`) repete o `11`/`21` e o `72` com outro sentido.
#[test]
fn objeto_embutido_nao_entorta_o_texto() {
    let embutido = "101\nEmbedded Object\n70\n1\n10\n1\n20\n0\n30\n0\n11\n13.03\n21\n35.13\n31\n0\n40\n4\n72\n2\n";
    let texto = |tipo: &str, proprio: &str| {
        let dxf = format!("0\nSECTION\n2\nENTITIES\n0\n{tipo}\n8\n0\n10\n5\n20\n5\n40\n0.2\n1\nNOTA\n{proprio}{embutido}0\nENDSEC\n0\nEOF\n");
        let a = abrir(dxf.as_bytes()).unwrap();
        let Geometria::Texto { ponto, rotacao, .. } = a.doc.entidades()[0].geometria else { panic!() };
        (ponto, rotacao)
    };
    assert_eq!(texto("MTEXT", ""), (p(5.0, 5.0), 0.0));
    let (_, girado) = texto("MTEXT", "11\n0\n21\n1\n");
    assert!((girado - 90.0).abs() < 1e-9, "a direção do próprio MTEXT vale: {girado}");
    assert_eq!(texto("ATTRIB", ""), (p(5.0, 5.0), 0.0), "o alinhamento de um atributo também não vem do embutido");
}

/// As linhas de um MTEXT de altura 0,2 em (5, 5), com os códigos `extra` (`41`, `50`, `71`…): texto e ponto.
fn linhas_do_mtext(texto: &str, extra: &str) -> Vec<(String, Ponto)> {
    let dxf = format!("0\nSECTION\n2\nENTITIES\n0\nMTEXT\n8\n0\n10\n5\n20\n5\n40\n0.2\n1\n{texto}\n{extra}0\nENDSEC\n0\nEOF\n");
    let a = abrir(dxf.as_bytes()).unwrap();
    // Regravado e reaberto, as linhas são as mesmas: não quebram de novo.
    for f in [Formato::Dxf, Formato::DxfR12] {
        let conteudos = |d: &Documento| geometrias(d).into_iter().map(|g| match g { Geometria::Texto { conteudo, .. } => conteudo, g => panic!("{g:?}") }).collect::<Vec<_>>();
        assert_eq!(conteudos(&abrir(&gravar(&a.doc, f).unwrap().bytes).unwrap().doc), conteudos(&a.doc));
    }
    geometrias(&a.doc).into_iter().map(|g| match g { Geometria::Texto { conteudo, ponto, .. } => (conteudo, ponto), g => panic!("{g:?}") }).collect()
}

#[test]
fn mtext_quebra_as_linhas_pela_largura_da_caixa() {
    let so_texto = |texto: &str, extra: &str| linhas_do_mtext(texto, extra).into_iter().map(|l| l.0).collect::<Vec<_>>();
    let notas = "PALAVRA ".repeat(12);
    let linhas = so_texto(&notas, "41\n4\n");
    assert!(linhas.len() > 1 && linhas.iter().all(|l| feathercad_io::pdf::largura_do_conteudo(l.trim_end(), 0.2) <= 4.0), "{linhas:?}");
    assert_eq!(linhas.join(" ").trim_end(), notas.trim_end(), "nenhuma palavra se perde");
    // Sem largura, nada muda.
    for extra in ["", "41\n0\n"] {
        assert_eq!(so_texto(&notas, extra), [notas.as_str()]);
    }
    // Palavra maior que a caixa fica inteira; `\P` continua valendo; o que cabe não muda, nem os espaços; `\~` não quebra.
    assert_eq!(so_texto("A PALAVRACOMPRIDADEMAIS B", "41\n1\n"), ["A", "PALAVRACOMPRIDADEMAIS", "B"]);
    assert_eq!(so_texto("{\\fArial|b0;\\C1;a   b}\\P\\W0.8;c", "41\n4\n"), ["a   b", "c"]);
    assert_eq!(so_texto("AAAA BBBB\\~CCCC", "41\n1.5\n"), ["AAAA", "BBBB CCCC"]);
    // A largura só no objeto embutido; e a de uma coluna, menor que a da caixa toda.
    assert_eq!(so_texto("AAAA BBBB", "101\nEmbedded Object\n40\n1\n"), ["AAAA", "BBBB"]);
    assert_eq!(so_texto("AAAA BBBB", "41\n9\n101\nEmbedded Object\n40\n9\n44\n1\n71\n2\n72\n2\n"), ["AAAA", "BBBB"]);
}

/// A ancoragem conta as linhas já quebradas, também com o texto girado.
#[test]
fn o_alinhamento_vertical_do_atributo_e_o_74_e_o_do_texto_e_o_73() {
    for (tipo, codigo, certo) in [("ATTRIB", 74, AlinhaV::Meio), ("ATTRIB", 73, AlinhaV::Base), ("TEXT", 73, AlinhaV::Meio)] {
        let dxf = format!("0\nSECTION\n2\nENTITIES\n0\n{tipo}\n8\n0\n10\n0\n20\n0\n40\n3\n1\nx\n72\n1\n11\n5\n21\n1.5\n{codigo}\n2\n0\nENDSEC\n0\nEOF\n");
        let g = geometrias(&abrir(dxf.as_bytes()).unwrap().doc);
        assert!(matches!(&g[..], [Geometria::Texto { h: AlinhaH::Centro, v, ponto, .. }] if *v == certo && ponto.x == 5.0), "{tipo} {codigo}: {g:?}");
    }
}

#[test]
fn a_largura_da_letra_e_a_altura_de_cada_linha_entram_e_voltam() {
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nTEXT\n8\n0\n10\n0\n20\n0\n40\n2\n41\n0.75\n1\nestreito\n0\nTEXT\n8\n0\n10\n0\n20\n5\n40\n2\n41\n1\n1\nnormal\n\
               0\nMTEXT\n8\n0\n10\n0\n20\n100\n40\n6\n1\nTITULO\\P{\\H0.5x;\\W0.8;menor}\\Pigual\\P\\H1.5;fixo\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    assert!(!chaves(&a.avisos).contains(&"aviso.textoSimplificado"), "{:?}", a.avisos);
    let ler = |d: &Documento| -> Vec<(String, f64, Option<f32>, f64)> {
        d.entidades().iter().filter_map(|e| match &e.geometria { Geometria::Texto { conteudo, altura, ponto, .. } => Some((conteudo.clone(), *altura, e.props.largura_texto, (ponto.y * 1e6).round() / 1e6)), _ => None }).collect()
    };
    // Topo de cada linha: a base da anterior, menos a entrelinha (5/3) da altura da linha, mais a altura dela.
    let certo = [("estreito", 2.0, Some(0.75), 0.0), ("normal", 2.0, None, 5.0), ("TITULO", 6.0, None, 100.0), ("menor", 3.0, Some(0.8), 92.0), ("igual", 6.0, None, 85.0), ("fixo", 1.5, None, 78.0)];
    assert_eq!(ler(&a.doc), certo.map(|(t, h, l, y)| (t.to_string(), h, l, y)));
    for f in [Formato::Dxf, Formato::DxfR12, Formato::Fcdz] {
        let volta = abrir(&gravar(&a.doc, f).unwrap().bytes).unwrap();
        assert_eq!(ler(&volta.doc).iter().map(|t| (t.1, t.2)).collect::<Vec<_>>(), certo.map(|t| (t.1, t.2)), "{f:?}");
    }
}

#[test]
fn mtext_quebrado_se_apoia_no_ponto_pelo_numero_de_linhas() {
    let passo = 0.2 * 5.0 / 3.0;
    let embaixo = linhas_do_mtext("AAAA BBBB", "41\n1\n71\n7\n");
    assert!((embaixo[0].1.y - (5.0 + passo)).abs() < 1e-9 && (embaixo[1].1.y - 5.0).abs() < 1e-9, "{embaixo:?}");
    let girado = linhas_do_mtext("AAAA BBBB", "41\n1\n50\n90\n");
    assert!((girado[1].1.x - (5.0 + passo)).abs() < 1e-9 && (girado[1].1.y - 5.0).abs() < 1e-9, "{girado:?}");
}

// ---------- hachura ----------

/// Um quadrado de lado 10 (polilinha) e, opcionalmente, uma ilha de lado 2 (arestas de linha).
fn dxf_hachura(solido: bool) -> String {
    let padrao = if solido { "" } else { "78\n1\n53\n45\n43\n0\n44\n0\n45\n0\n46\n2\n79\n0\n" };
    format!(
        "0\nSECTION\n2\nENTITIES\n0\nHATCH\n8\n0\n10\n0\n20\n0\n30\n0\n2\n{}\n70\n{}\n71\n0\n91\n2\n\
         92\n3\n72\n0\n73\n1\n93\n4\n10\n0\n20\n0\n10\n10\n20\n0\n10\n10\n20\n10\n10\n0\n20\n10\n97\n0\n\
         92\n0\n93\n2\n72\n1\n10\n4\n20\n4\n11\n6\n21\n4\n72\n2\n10\n5\n20\n4\n40\n1\n50\n0\n51\n360\n73\n1\n97\n0\n\
         75\n0\n76\n1\n52\n0\n41\n1\n77\n0\n{}47\n1\n98\n0\n0\nENDSEC\n0\nEOF\n",
        if solido { "SOLID" } else { "ANSI31" },
        i32::from(solido),
        padrao
    )
}

#[test]
fn hachura_associativa_com_handles_e_contagem_absurda_de_tracos() {
    // Handles de origem (330) têm letras; a contagem 79 vem do arquivo e não pode girar sem dados (travava a abertura).
    let dxf = dxf_hachura(false).replacen("97\n0\n", "97\n2\n330\n2F\n330\n3A\n", 1).replace("79\n0\n", "79\n1000000000000\n");
    let a = abrir(dxf.as_bytes()).unwrap();
    let Geometria::Hachura { contornos, padrao, .. } = &a.doc.entidades()[0].geometria else { panic!("{:?}", a.avisos) };
    assert_eq!(contornos.len(), 2, "a ilha depois dos handles não se perde");
    assert!(padrao[0].tracos.is_empty());
}

#[test]
fn le_hachura_solida_com_contorno_de_polilinha_e_de_arestas() {
    let a = abrir(dxf_hachura(true).as_bytes()).unwrap();
    assert!(a.avisos.is_empty(), "{:?}", a.avisos);
    let Geometria::Hachura { contornos, padrao, nome } = &a.doc.entidades()[0].geometria else { panic!() };
    assert_eq!((contornos.len(), contornos[0].len(), nome.as_str()), (2, 4, "SOLID"));
    assert!(padrao.is_empty());
    // A aresta-linha soma 2 pontos e o círculo 3 (duas meias-voltas), menos o repetido.
    assert!(contornos[1].len() > 3);
}

#[test]
fn arco_do_contorno_da_hachura_entra_exato() {
    // A reta chega em (6, 4), onde o círculo de raio 1 começa: duas meias-voltas, sem perder a primeira.
    let a = abrir(dxf_hachura(true).as_bytes()).unwrap();
    let Geometria::Hachura { contornos, .. } = &a.doc.entidades()[0].geometria else { panic!() };
    let curvas: Vec<f64> = contornos[1].iter().map(|v| v.bulge).collect();
    assert!(contornos[1].len() == 4 && (curvas[1] - 1.0).abs() < 1e-9 && (curvas[2] - 1.0).abs() < 1e-9, "{:?}", contornos[1]);
}

#[test]
fn le_hachura_de_padrao_com_as_linhas_da_definicao() {
    let a = abrir(dxf_hachura(false).as_bytes()).unwrap();
    let Geometria::Hachura { padrao, .. } = &a.doc.entidades()[0].geometria else { panic!() };
    assert_eq!(padrao.len(), 1);
    assert_eq!((padrao[0].angulo, padrao[0].dy), (45.0, 2.0));
}

#[test]
fn hachura_ida_e_volta_no_fcdz_e_avisa_que_o_dxf_r12_nao_a_grava() {
    let d = abrir(dxf_hachura(false).as_bytes()).unwrap().doc;
    let g = gravar(&d, Formato::Fcdz).unwrap();
    assert_eq!(geometrias(&abrir(&g.bytes).unwrap().doc), geometrias(&d));
    let dxf = gravar(&d, Formato::DxfR12).unwrap();
    assert!(dxf.avisos.iter().any(|m| m.chave == "aviso.hachuraDecomposta"), "{:?}", dxf.avisos);
}

#[test]
fn dxf_r12_grava_hachura_de_padrao_como_linhas_e_solida_como_triangulos_e_avisa_da_ilha() {
    // Padrão: linhas a 45° a cada 2 de deslocamento em Y; o quadrado 10×10 tem ilha, que vaza as linhas.
    let d = abrir(dxf_hachura(false).as_bytes()).unwrap().doc;
    let volta = abrir(&gravar(&d, Formato::DxfR12).unwrap().bytes).unwrap().doc;
    let n = volta.entidades().iter().filter(|e| matches!(e.geometria, Geometria::Linha { .. })).count();
    assert!(n > 5 && volta.entidades().iter().all(|e| !matches!(e.geometria, Geometria::Hachura { .. })), "{n} linhas");
    // Sólida sem ilha → triângulos SOLID que voltam como hachuras sólidas.
    let sem_ilha = "0\nSECTION\n2\nENTITIES\n0\nHATCH\n8\n0\n2\nSOLID\n70\n1\n91\n1\n92\n3\n72\n0\n73\n1\n93\n5\n10\n0\n20\n0\n10\n4\n20\n0\n10\n4\n20\n2\n10\n2\n20\n2\n10\n2\n20\n4\n97\n0\n75\n0\n76\n1\n78\n0\n0\nENDSEC\n0\nEOF\n";
    let d = abrir(sem_ilha.as_bytes()).unwrap().doc;
    let g = gravar(&d, Formato::DxfR12).unwrap();
    assert!(g.avisos.iter().any(|m| m.chave == "aviso.hachuraDecomposta"), "{:?}", g.avisos);
    let volta = abrir(&g.bytes).unwrap().doc;
    assert_eq!(volta.entidades().len(), 3, "5 vértices → 3 triângulos");
    assert!(volta.entidades().iter().all(|e| matches!(&e.geometria, Geometria::Hachura { padrao, .. } if padrao.is_empty())));
    // Sólida com ilha: o buraco continua aberto (quadrado 10×10 menos o círculo de raio 1, em cordas de até 1/2000 do desenho).
    let g = gravar(&abrir(dxf_hachura(true).as_bytes()).unwrap().doc, Formato::DxfR12).unwrap();
    assert!(g.avisos.iter().any(|m| m.chave == "aviso.hachuraDecomposta"), "{:?}", g.avisos);
    let volta = abrir(&g.bytes).unwrap().doc;
    assert!((area_cheia(&volta) - (100.0 - std::f64::consts::PI)).abs() < 0.03, "{}", area_cheia(&volta));
}

/// A área das hachuras cheias sem ilha (os `SOLID` lidos).
fn area_cheia(d: &Documento) -> f64 {
    d.entidades().iter().filter_map(|e| match &e.geometria {
        Geometria::Hachura { contornos, .. } => Some(contornos[0].iter().zip(contornos[0].iter().cycle().skip(1)).map(|(a, b)| a.p.x * b.p.y - b.p.x * a.p.y).sum::<f64>().abs() / 2.0),
        _ => None,
    }).sum()
}

#[test]
fn hachura_detalhada_demais_deixa_o_contorno_no_dxf() {
    let dxf = dxf_hachura(false).replace("46\n2\n", "46\n0.00001\n");
    let g = gravar(&abrir(dxf.as_bytes()).unwrap().doc, Formato::DxfR12).unwrap();
    assert!(g.avisos.iter().any(|m| m.chave == "aviso.hachuraSoContorno"), "{:?}", g.avisos);
    let volta = abrir(&g.bytes).unwrap().doc;
    assert_eq!(volta.entidades().iter().filter(|e| matches!(e.geometria, Geometria::Polilinha { fechada: true, .. })).count(), 2, "o quadrado e a ilha");
}

/// Regravar o que o próprio app gravou não perde mais nada: sem aviso ao abrir nem ao gravar (senão cada Ctrl+S perguntaria).
#[test]
fn o_dxf_do_proprio_app_reabre_e_regrava_sem_aviso() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testes");
    let mut n = 0;
    for pasta in ["amostras", "amostras-terceiros"] {
        for f in fs::read_dir(raiz.join(pasta)).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "dxf")) {
            let original = abrir(&fs::read(f.path()).unwrap()).unwrap().doc;
            for formato in [Formato::Dxf, Formato::DxfR12] {
                let quem = format!("{:?} {formato:?}", f.file_name());
                let g = gravar(&original, formato).unwrap();
                let hachura = String::from_utf8_lossy(&g.bytes).contains("\n0\nHATCH\n");
                assert!(formato == Formato::Dxf || !hachura, "o R12 não tem HATCH");
                let a = abrir(&g.bytes).unwrap();
                assert!(a.avisos.is_empty(), "{quem} ao reabrir: {:?}", a.avisos);
                let g2 = gravar(&a.doc, formato).unwrap();
                // A imagem cujo arquivo não está aqui continua sem estar.
                let novos: Vec<_> = chaves(&g2.avisos).into_iter().filter(|c| *c != "aviso.imagemSemArquivo").collect();
                assert!(novos.is_empty(), "{quem} ao regravar: {novos:?}");
                assert_eq!(geometrias(&abrir(&g2.bytes).unwrap().doc), geometrias(&a.doc), "{quem}");
            }
            n += 1;
        }
    }
    assert!(n >= 40, "{n} amostras");
}

/// Uma seção ENTITIES com as tags dadas (código e valor separados por espaço, `|` entre tags).
fn com_entidades(cabecalho: &str, tags: &str) -> String {
    let linhas = |t: &str| t.split('|').filter(|t| !t.is_empty()).map(|t| t.replacen(' ', "\n", 1) + "\n").collect::<String>();
    format!("{}0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n", linhas(cabecalho), linhas(tags))
}

fn chaves(v: &[feathercad_core::sessao::Mensagem]) -> Vec<&str> {
    v.iter().map(|m| m.chave.as_str()).collect()
}

#[test]
fn o_que_o_leitor_nao_guarda_vira_aviso_e_o_simples_nao() {
    let linha = "0 LINE|8 0|10 0|20 0|11 1|21 1";
    let texto = "0 TEXT|8 0|10 0|20 0|40 1|1 a";
    let lw = "0 LWPOLYLINE|8 0|90 2|10 0|20 0|10 1|20 1";
    let casos = [
        (format!("{lw}|43 0.5"), "aviso.larguraIgnorada"),
        ("0 POLYLINE|8 0|66 1|0 VERTEX|8 0|10 0|20 0|40 0.2|0 VERTEX|8 0|10 1|20 0|0 SEQEND".into(), "aviso.larguraIgnorada"),
        (format!("{texto}|51 15"), "aviso.textoSimplificado"),
        (format!("{texto}|7 ROMANO"), "aviso.textoSimplificado"),
        ("0 ATTRIB|8 0|10 0|20 0|40 1|1 a|2 TAG|70 1".into(), "aviso.atributoSolto"),
        ("0 ATTDEF|8 0|10 0|20 0|40 1|1 a|2 TAG".into(), "aviso.atributoSolto"),
        (format!("{linha}|6 GAS"), "aviso.linhaTrocada"),
        (format!("{linha}|48 2"), "aviso.linhaTrocada"),
        ("0 INSERT|8 0|2 B|10 0|20 0|41 2|42 2|43 5".into(), "aviso.plano3d"),
        (format!("{linha}|62 0"), "aviso.porBloco"),
        (format!("{linha}|6 ByBlock"), "aviso.porBloco"),
        (format!("{linha}|370 -2"), "aviso.porBloco"),
        ("0 3DFACE|8 0|10 0|20 0|11 1|21 0|12 1|22 1|70 1".into(), "aviso.aparenciaIgnorada"),
        ("0 POLYLINE|8 0|66 1|70 4|0 VERTEX|8 0|10 0|20 0|0 VERTEX|8 0|10 1|20 0|0 SEQEND".into(), "aviso.convertidos"),
        (format!("{texto}|220 1|230 0"), "aviso.plano3d"),
        (format!("{linha}|39 2"), "aviso.plano3d"),
        (format!("{linha}|440 33554559"), "aviso.aparenciaIgnorada"),
        (format!("{linha}|1001 APP|1000 x"), "aviso.dadosExtras"),
        ("0 ELLIPSE|8 0|10 0|20 0|11 2|21 0|40 0.5|41 0|42 6.283185307".into(), "aviso.convertidos"),
    ];
    for (tags, chave) in casos {
        let a = abrir(com_entidades("0 SECTION|2 BLOCKS|0 BLOCK|2 B|0 ENDBLK|0 ENDSEC", &tags).as_bytes()).unwrap();
        assert_eq!(chaves(&a.avisos), [chave], "{tags}");
    }
    // O que volta igual não avisa, nem o $LTSCALE sem linha tracejada.
    let simples = format!("{linha}|6 BYLAYER|48 1|0 LINE|8 0|10 0|20 0|11 1|21 1|6 CONTINUOUS|39 0|{texto}|7 Standard|41 1|51 0|210 0|220 0|230 1|{lw}|43 0|38 5|0 CIRCLE|8 0|10 0|20 0|40 1|230 -1");
    let escala = "0 SECTION|2 HEADER|9 $LTSCALE|40 10|0 ENDSEC";
    assert!(abrir(com_entidades(escala, &simples).as_bytes()).unwrap().avisos.is_empty());
    let a = abrir(com_entidades(escala, &format!("{linha}|6 DASHED")).as_bytes()).unwrap();
    assert_eq!(chaves(&a.avisos), ["aviso.escalaDeLinha"]);
}

#[test]
fn o_escritor_r12_avisa_camada_grupo_e_layout_e_guarda_o_z_e_a_linha_continua() {
    use feathercad_core::documento::{InfoLayout, Propriedades, TipoLinha};
    let nova = |geometria, props| NovaEntidade { camada: 1, cor: None, geometria, props, espaco: Default::default() };
    let z = |x: f64| Ponto::novo3d(x, 1.0, 7.5);
    let bloco = Bloco { nome: "B".into(), base: Ponto::novo3d(0.0, 0.0, 2.0), entidades: vec![nova(Geometria::Ponto { p: z(0.0) }, Propriedades::default())] };
    let pecas = vec![
        nova(Geometria::Circulo { centro: z(0.0), raio: 1.0 }, Propriedades { tipo_linha: Some(TipoLinha::Continua), ..Default::default() }),
        nova(Geometria::Arco { centro: z(1.0), raio: 1.0, inicio: 0.0, fim: 90.0 }, Propriedades::default()),
        nova(Geometria::Insercao { bloco: 0, ponto: z(2.0), escala_x: 1.0, escala_y: 1.0, rotacao: 0.0 }, Propriedades::default()),
    ];
    let camadas = vec![Camada::nova("0", 0xFF_FF_FF), Camada { tipo_linha: TipoLinha::Tracejada, ..Camada::nova("T", 0xFF_00_00) }];
    let mut d = Documento::de_partes_com_blocos(camadas.clone(), 0, vec![bloco.clone()], pecas.clone());
    let g = gravar(&d, Formato::DxfR12).unwrap();
    assert!(g.avisos.is_empty(), "{:?}", g.avisos);
    let volta = abrir(&g.bytes).unwrap().doc;
    assert_eq!(geometrias(&volta), geometrias(&d), "o Z fica");
    assert_eq!(volta.blocos(), d.blocos());
    assert_eq!(volta.entidades()[0].props.tipo_linha, Some(TipoLinha::Continua), "contínua numa camada tracejada");
    d.layouts_mut().push(InfoLayout { nome: "Prancha".into(), papel: "A1".into(), largura_mm: 841.0, altura_mm: 594.0, viewports: Vec::new(), viewport_ativa: None });
    assert_eq!(chaves(&gravar(&d, Formato::DxfR12).unwrap().avisos), ["aviso.layoutNaoGravado"]);
    let mut camadas = camadas;
    (camadas[0].plotar, camadas[1].transparencia) = (false, 50);
    let mut pecas = pecas;
    pecas[0].props.grupo = Some(1);
    pecas[1].props.grupo = Some(1);
    let g = gravar(&Documento::de_partes_com_blocos(camadas, 0, vec![bloco], pecas), Formato::DxfR12).unwrap();
    assert_eq!(chaves(&g.avisos), ["aviso.grupoNaoGravado", "aviso.camadaNaoGravada"]);
    assert_eq!((g.avisos[0].vars["n"].as_str(), g.avisos[1].vars["n"].as_str()), ("1", "2"));
}

#[test]
fn amostras_de_hachura_abrem_desenham_e_nao_acusam_mais_hatch() {
    use feathercad_core::quadro::montar;
    use feathercad_core::vista::Vista;
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testes/amostras");
    let mut com_hachura = 0;
    for f in fs::read_dir(raiz).unwrap().flatten() {
        let nome = f.file_name().to_string_lossy().to_string();
        if !nome.contains("hatch") {
            continue;
        }
        let Ok(a) = abrir(&fs::read(f.path()).unwrap()) else { continue };
        // Convertida (elipse no contorno) não é ficar de fora.
        for m in a.avisos.iter().filter(|m| m.chave != "aviso.convertidos") {
            let tipos = m.vars.get("tipos").cloned().unwrap_or_default();
            assert!(!tipos.contains("HATCH"), "{nome}: {tipos}");
        }
        let vista = Vista::inicial(800.0, 600.0).ajustar(a.doc.caixa());
        let q = montar(&a.doc, &vista, None, None, false);
        assert!(q.starts_with(b"FCQ1"), "{nome}");
        com_hachura += a.doc.entidades().iter().filter(|e| matches!(e.geometria, Geometria::Hachura { .. })).count();
    }
    assert!(com_hachura > 0, "as amostras de hachura deviam trazer hachuras");
}

/// Relatório da bateria: `cargo test bateria -- --nocapture --ignored`.
#[test]
#[ignore]
fn bateria_relatorio() {
    use feathercad_core::quadro::montar;
    use feathercad_core::vista::Vista;
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testes");
    let mut arquivos: Vec<_> = ["amostras", "amostras-terceiros"].iter().flat_map(|p| fs::read_dir(raiz.join(p)).unwrap().flatten().map(|f| f.path())).filter(|p| p.extension().and_then(|e| e.to_str()) == Some("dxf")).collect();
    arquivos.sort();
    for f in arquivos {
        let nome = f.file_name().unwrap().to_string_lossy().to_string();
        match abrir(&fs::read(&f).unwrap()) {
            Err(e) => println!("ERRO  {nome}: {e}"),
            Ok(a) => {
                let vista = Vista::inicial(800.0, 600.0).ajustar(a.doc.caixa());
                let q = montar(&a.doc, &vista, None, None, false);
                let avisos: Vec<String> = a.avisos.iter().map(|m| format!("{} {:?}", m.chave, m.vars.get("tipos"))).collect();
                println!("ok    {nome}: {} entidades, {} blocos, {} bytes de quadro {}", a.doc.entidades().len(), a.doc.blocos().len(), q.len(), avisos.join(" | "));
            }
        }
    }
}

#[test]
fn mtext_paragrafo_minusculo_nao_quebra_linha_coluna_quebra_e_vazio_nao_avisa() {
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nMTEXT\n8\n0\n10\n0\n20\n0\n40\n1\n1\n\\pxqr;um\\Ndois^Itres\n0\nMTEXT\n8\n0\n10\n0\n20\n0\n40\n1\n1\n\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    let t: Vec<_> = a.doc.entidades().iter().filter_map(|e| match &e.geometria { Geometria::Texto { conteudo, .. } => Some(conteudo.clone()), _ => None }).collect();
    assert_eq!(t, ["um", "dois tres"]);
    assert_eq!(chaves(&a.avisos), ["aviso.convertidos"]);
}

// ---------- ELLIPSE, SPLINE, SOLID, 3DFACE, POINT, MINSERT, tabela ----------

fn entidades_do(dxf_corpo: &str) -> Vec<Geometria> {
    let dxf = format!("0\nSECTION\n2\nENTITIES\n{dxf_corpo}0\nENDSEC\n0\nEOF\n");
    let a = abrir(dxf.as_bytes()).unwrap();
    assert!(a.avisos.iter().all(|m| m.chave == "aviso.convertidos"), "{:?}", a.avisos);
    geometrias(&a.doc)
}

#[test]
fn elipse_completa_fecha_e_passa_pelas_pontas_dos_eixos() {
    let g = entidades_do("0\nELLIPSE\n8\n0\n10\n0\n20\n0\n11\n4\n21\n0\n40\n0.5\n41\n0\n42\n6.283185307179586\n");
    let Geometria::Polilinha { vertices, fechada } = &g[0] else { panic!("{g:?}") };
    assert!(*fechada);
    let (xs, ys): (Vec<f64>, Vec<f64>) = vertices.iter().map(|v| (v.p.x, v.p.y)).unzip();
    let max = |v: &[f64]| v.iter().cloned().fold(f64::MIN, f64::max);
    assert!((max(&xs) - 4.0).abs() < 1e-9 && (max(&ys) - 2.0).abs() < 0.01, "semi-eixos 4 e 2 (amostrado de 4 em 4 graus)");
}

#[test]
fn spline_de_grau_1_passa_pelos_controles_e_a_de_grau_2_fica_dentro_do_casco() {
    // Grau 1 com nós 0,0,1,2,2: a curva é o próprio polígono de controle.
    let g = entidades_do("0\nSPLINE\n8\n0\n70\n8\n71\n1\n72\n5\n73\n3\n40\n0\n40\n0\n40\n1\n40\n2\n40\n2\n10\n0\n20\n0\n10\n2\n20\n2\n10\n4\n20\n0\n");
    let Geometria::Polilinha { vertices, .. } = &g[0] else { panic!("{g:?}") };
    assert!(vertices.iter().all(|v| (v.p.y - (2.0 - (v.p.x - 2.0).abs())).abs() < 1e-6), "todo ponto está no triângulo 0,0 → 2,2 → 4,0");
    assert!((vertices.first().unwrap().p.x).abs() < 1e-9 && (vertices.last().unwrap().p.x - 4.0).abs() < 1e-3);
    // Grau 2 (Bézier): o ponto do meio é (0.25·P0 + 0.5·P1 + 0.25·P2) = (2, 1).
    let g = entidades_do("0\nSPLINE\n8\n0\n70\n8\n71\n2\n72\n6\n73\n3\n40\n0\n40\n0\n40\n0\n40\n1\n40\n1\n40\n1\n10\n0\n20\n0\n10\n2\n20\n2\n10\n4\n20\n0\n");
    let Geometria::Polilinha { vertices, .. } = &g[0] else { panic!() };
    assert!(vertices.iter().any(|v| (v.p.x - 2.0).abs() < 0.05 && (v.p.y - 1.0).abs() < 0.05));
}

#[test]
fn solid_vira_area_cheia_na_ordem_certa_e_3dface_vira_contorno_fechado_e_point_um_ponto() {
    let g = entidades_do("0\nSOLID\n8\n0\n10\n0\n20\n0\n11\n4\n21\n0\n12\n0\n22\n3\n13\n4\n23\n3\n0\n3DFACE\n8\n0\n10\n0\n20\n0\n11\n1\n21\n0\n12\n1\n22\n1\n13\n1\n23\n1\n0\nPOINT\n8\n0\n10\n7\n20\n8\n");
    let Geometria::Hachura { contornos, padrao, .. } = &g[0] else { panic!() };
    assert!(padrao.is_empty());
    let pts: Vec<(f64, f64)> = contornos[0].iter().map(|v| (v.p.x, v.p.y)).collect();
    assert_eq!(pts, [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)], "1, 2, 4, 3: sem cruzar");
    assert!(matches!(&g[1], Geometria::Face3D { p1, p2, p3, p4 } if *p1 == p(0.0, 0.0) && *p2 == p(1.0, 0.0) && *p3 == p(1.0, 1.0) && *p4 == p(1.0, 1.0)), "o 3DFACE vira Face3D");
    assert_eq!(g[2], Geometria::Ponto { p: p(7.0, 8.0) });
}

#[test]
fn minsert_expande_a_matriz_com_o_giro_do_insert() {
    let dxf = "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n8\n0\n2\nb\n10\n0\n20\n0\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n1\n21\n0\n0\nENDBLK\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nINSERT\n8\n0\n2\nb\n10\n10\n20\n0\n50\n90\n70\n3\n71\n2\n44\n5\n45\n7\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    assert_eq!(chaves(&a.avisos), ["aviso.convertidos"]);
    let g = geometrias(&a.doc);
    assert_eq!(g.len(), 6);
    // Coluna 1, linha 0, giro 90°: o passo de 5 vai para +Y.
    assert!(matches!(&g[1], Geometria::Insercao { ponto, .. } if (ponto.x - 10.0).abs() < 1e-9 && (ponto.y - 5.0).abs() < 1e-9), "{:?}", g[1]);
}

#[test]
fn tabela_e_cotas_de_arco_usam_o_bloco_anonimo() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testes/amostras");
    let a = abrir(&fs::read(raiz.join("acad_table_simple.dxf")).unwrap()).unwrap();
    assert_eq!(chaves(&a.avisos), ["aviso.convertidos", "aviso.porBloco", "aviso.definicoesIgnoradas"]);
    assert!(a.doc.entidades().iter().any(|e| matches!(e.geometria, Geometria::Insercao { .. })), "a tabela virou INSERT do bloco dela");
}

#[test]
fn ponto_e_polilinha_de_elipse_gravam_e_voltam_no_dxf_e_no_fcdz() {
    let d = Documento::de_partes_com_blocos(Vec::new(), 0, Vec::new(), vec![nova(Geometria::Ponto { p: p(1.0, 2.0) })]);
    for f in [Formato::Dxf, Formato::DxfR12, Formato::Fcdz] {
        assert_eq!(geometrias(&abrir(&gravar(&d, f).unwrap().bytes).unwrap().doc), geometrias(&d), "{f:?}");
    }
}

#[test]
fn multileader_vira_linha_ate_o_pouso_mais_o_dogleg_e_o_texto() {
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nMULTILEADER\n8\n0\n100\nAcDbMLeader\n300\nCONTEXT_DATA{\n40\n1\n41\n0.5\n290\n1\n304\nLEADER\\PSegunda\n12\n10\n22\n20\n302\nLEADER{\n290\n1\n291\n1\n10\n8\n20\n20\n11\n1\n21\n0\n40\n2\n304\nLEADER_LINE{\n10\n0\n20\n0\n91\n0\n305\n}\n303\n}\n301\n}\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    assert_eq!(chaves(&a.avisos), ["aviso.convertidos"], "{:?}", a.avisos);
    let g = geometrias(&a.doc);
    let Geometria::Polilinha { vertices, fechada: false } = &g[0] else { panic!("{g:?}") };
    let pts: Vec<(f64, f64)> = vertices.iter().map(|v| (v.p.x, v.p.y)).collect();
    assert_eq!(pts, [(0.0, 0.0), (8.0, 20.0), (10.0, 20.0)]);
    let textos: Vec<_> = g.iter().filter_map(|g| match g { Geometria::Texto { conteudo, ponto, .. } => Some((conteudo.as_str(), ponto.x, ponto.y)), _ => None }).collect();
    assert_eq!(textos.len(), 2);
    assert_eq!((textos[0].0, textos[0].1, textos[0].2), ("LEADER", 10.0, 20.0));
    assert_eq!(textos[1].0, "Segunda");

    // `171` = 3: o texto termina no ponto. O `171` e o `42` de fora do contexto (depois) não contam.
    let direita = dxf.replacen("22\n20\n302", "22\n20\n42\n0\n171\n3\n302", 1).replacen("301\n}\n", "301\n}\n42\n9\n171\n1\n", 1);
    let g = geometrias(&abrir(direita.as_bytes()).unwrap().doc);
    assert!(g.iter().filter(|g| matches!(g, Geometria::Texto { .. })).all(|g| matches!(g, Geometria::Texto { h: AlinhaH::Direita, v: AlinhaV::Topo, rotacao, .. } if *rotacao == 0.0)), "{g:?}");
}

#[test]
fn leader_vira_polilinha_solto_e_dentro_de_bloco() {
    // O `11` é da direção horizontal, não um vértice; `72` = 1 é trajeto spline, que passa pelos mesmos vértices.
    let leader = |trajeto: u8| format!("0\nLEADER\n8\nCHAMADA\n62\n1\n71\n1\n72\n{trajeto}\n73\n0\n76\n3\n10\n0\n20\n0\n30\n0\n10\n5\n20\n5\n30\n0\n10\n9\n20\n5\n30\n0\n211\n1\n221\n0\n231\n0\n");
    let dxf = format!(
        "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nB\n10\n0\n20\n0\n{}0\nENDBLK\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n",
        leader(0),
        leader(1)
    );
    let a = abrir(dxf.as_bytes()).unwrap();
    assert_eq!(chaves(&a.avisos), ["aviso.convertidos"], "{:?}", a.avisos);
    assert_eq!((a.doc.camadas()[a.doc.entidades()[0].camada].nome.as_str(), a.doc.entidades()[0].cor), ("CHAMADA", Some(0xFF0000)));
    for g in [&a.doc.entidades()[0].geometria, &a.doc.blocos()[0].entidades[0].geometria] {
        let Geometria::Polilinha { vertices, fechada: false } = g else { panic!("{g:?}") };
        assert_eq!(vertices.iter().map(|v| v.p).collect::<Vec<_>>(), [p(0.0, 0.0), p(5.0, 5.0), p(9.0, 5.0)]);
    }
    let curto = abrir(b"0\nSECTION\n2\nENTITIES\n0\nLEADER\n8\n0\n10\n0\n20\n0\n0\nENDSEC\n0\nEOF\n").unwrap();
    assert!(curto.avisos.iter().any(|m| m.chave == "aviso.entidadesIgnoradas"), "{:?}", curto.avisos);
}

#[test]
fn as_chamadas_ganham_a_ponta_de_seta_do_estilo_ou_a_delas() {
    let tabelas = "0\nSECTION\n2\nTABLES\n0\nBLOCK_RECORD\n5\nA1\n2\n_Dot\n0\nBLOCK_RECORD\n5\nA2\n2\n_Open30\n0\nBLOCK_RECORD\n5\nA3\n2\n_None\n\
0\nDIMSTYLE\n105\n9\n2\nEst\n40\n2\n41\n0.5\n341\n0\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n";
    let geos = |entidade: &str| geometrias(&abrir(format!("{tabelas}{entidade}0\nENDSEC\n0\nEOF\n").as_bytes()).unwrap().doc);
    let leader = |seta: u8, x: u8, extra: &str| geos(&format!("0\nLEADER\n8\n0\n3\nEst\n71\n{seta}\n10\n0\n20\n0\n10\n{x}\n20\n0\n10\n20\n20\n5\n{extra}"));
    let sobre = |pares: &str| format!("1001\nACAD\n1000\nDSTYLE\n1002\n{{\n{pares}1002\n}}\n");
    let contorno = |g: &[Geometria]| match &g[1] { Geometria::Hachura { contornos, .. } => contornos[0].clone(), g => panic!("{g:?}") };
    let perto = |a: Ponto, b: Ponto| assert!(a.distancia(b) < 1e-9, "{a:?} {b:?}");

    // Do estilo: a cheia, 0,5 × 2 = 1 de comprimento, com a ponta no primeiro vértice.
    let c = contorno(&leader(1, 10, ""));
    assert_eq!(c.len(), 3);
    perto(c[0].p, p(0.0, 0.0));
    assert!((c[1].p.x - 1.0).abs() < 1e-9 && (c[2].p.x - 1.0).abs() < 1e-9);
    // Trocada no próprio objeto: a bolinha de diâmetro 3 × 2, centrada no vértice.
    let c = contorno(&leader(1, 20, &sobre("1070\n41\n1040\n3\n1070\n341\n1005\nA1\n")));
    assert_eq!((c.len(), c[0].bulge, c[1].bulge), (2, 1.0, 1.0));
    perto(c[0].p, p(-3.0, 0.0));
    perto(c[1].p, p(3.0, 0.0));
    // Sem ponta: desligada, `_None`, e a linha curta demais para ela.
    for g in [leader(0, 10, ""), leader(1, 10, &sobre("1070\n341\n1005\nA3\n")), leader(1, 1, "")] {
        assert_eq!(g.len(), 1, "{g:?}");
    }

    // MULTILEADER: o tamanho é o do contexto (2), não o `42` de fora (45); a aberta de 30° são dois traços.
    let g = geos("0\nMULTILEADER\n8\n0\n300\nCONTEXT_DATA{\n40\n1\n41\n2\n140\n2\n302\nLEADER{\n10\n0\n20\n10\n11\n1\n21\n0\n40\n0\n304\nLEADER_LINE{\n10\n0\n20\n0\n305\n}\n303\n}\n301\n}\n342\nA2\n42\n45\n");
    let Geometria::Polilinha { vertices, fechada: false } = &g[1] else { panic!("{g:?}") };
    let lado = 2.0 * 15f64.to_radians().tan();
    for (v, q) in vertices.iter().zip([p(-lado, 2.0), p(0.0, 0.0), p(lado, 2.0)]) {
        perto(v.p, q);
    }
}

#[test]
fn circuit_diagram_grava_todas_as_hachuras_no_dxf() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testes/amostras-terceiros/Circuit diagram_OXB_T.dxf");
    let a = abrir(&fs::read(raiz).unwrap()).unwrap();
    let g = gravar(&a.doc, Formato::DxfR12).unwrap();
    let chaves: Vec<_> = g.avisos.iter().map(|m| m.chave.as_str()).collect();
    assert!(!chaves.contains(&"aviso.hachuraSoContorno"), "{:?}", g.avisos);
    assert!(chaves.contains(&"aviso.hachuraDecomposta"), "as 16 hachuras viraram triângulos");
}

#[test]
fn hachura_solida_de_circulo_em_coordenada_grande_ainda_grava_no_dxf() {
    // Duas meias-voltas (bulge 1) de raio 2, longe da origem: a tolerância precisa seguir o tamanho da hachura.
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nHATCH\n8\n0\n2\nSOLID\n70\n1\n91\n1\n92\n3\n72\n1\n73\n1\n93\n2\n10\n100000\n20\n200000\n42\n1\n10\n100004\n20\n200000\n42\n1\n97\n0\n75\n0\n76\n1\n78\n0\n0\nENDSEC\n0\nEOF\n";
    let d = abrir(dxf.as_bytes()).unwrap().doc;
    let g = gravar(&d, Formato::DxfR12).unwrap();
    assert!(g.avisos.iter().all(|m| m.chave != "aviso.hachuraSoContorno"), "{:?}", g.avisos);
    assert!(abrir(&g.bytes).unwrap().doc.entidades().len() > 10, "o círculo virou triângulos");
}

#[test]
fn espessura_e_tipo_de_linha_do_dxf_entram_e_o_tipo_volta_na_gravacao() {
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n6\nDASHED2\n370\n50\n10\n0\n20\n0\n11\n5\n21\n0\n0\nLINE\n8\n0\n6\nBYLAYER\n370\n-1\n10\n0\n20\n1\n11\n5\n21\n1\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    let e = a.doc.entidades();
    assert_eq!((e[0].props.espessura, e[0].props.tipo_linha), (Some(0.5), Some(feathercad_core::documento::TipoLinha::Tracejada)));
    assert_eq!((e[1].props.espessura, e[1].props.tipo_linha), (None, None), "por camada não é propriedade da entidade");
    let volta = abrir(&gravar(&a.doc, Formato::Dxf).unwrap().bytes).unwrap().doc;
    assert_eq!(volta.entidades()[0].props.tipo_linha, Some(feathercad_core::documento::TipoLinha::Tracejada));
    // O .fcdz guarda a espessura também (o R12 não tem).
    let z = abrir(&gravar(&a.doc, Formato::Fcdz).unwrap().bytes).unwrap().doc;
    assert_eq!(z.entidades()[0].props, e[0].props);
}

#[test]
fn a_unidade_do_desenho_faz_ida_e_volta_nos_dois_formatos() {
    use feathercad_core::documento::{Documento, Unidade};
    use feathercad_io::{abrir, gravar, Formato};
    for u in Unidade::TODAS {
        let doc = Documento::default().com_unidade(Some(u));
        for formato in [Formato::Dxf, Formato::DxfR12, Formato::Fcdz] {
            let volta = abrir(&gravar(&doc, formato).unwrap().bytes).unwrap().doc;
            assert_eq!(volta.unidade(), Some(u), "{formato:?} {u:?}");
        }
    }
    let sem = Documento::default();
    for formato in [Formato::Dxf, Formato::DxfR12, Formato::Fcdz] {
        assert_eq!(abrir(&gravar(&sem, formato).unwrap().bytes).unwrap().doc.unidade(), None);
    }
}

#[test]
fn dxf_em_pes_ou_polegadas_abre_na_unidade_dele_sem_converter() {
    use feathercad_core::documento::Unidade;
    for (codigo, unidade, chave) in [("1", Some(Unidade::Polegada), Some("aviso.conferirPolegada")), ("2", Some(Unidade::Pe), Some("aviso.conferirPe")), ("6", Some(Unidade::Metro), None), ("3", None, None)] {
        let dxf = format!("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n{codigo}\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n10\n21\n0\n0\nENDSEC\n0\nEOF\n");
        let a = abrir(dxf.as_bytes()).unwrap();
        assert_eq!(a.doc.unidade(), unidade);
        assert_eq!(a.doc.entidades()[0].geometria, Geometria::Linha { a: Ponto::novo(0.0, 0.0), b: Ponto::novo(10.0, 0.0) });
        assert_eq!(feathercad_io::conferir_unidade(&a.doc).map(|m| m.chave).as_deref(), chave);
        // Só a unidade que o app não conhece é perda.
        assert_eq!(a.avisos.is_empty(), unidade.is_some(), "{codigo}: {:?}", a.avisos);
        if unidade.is_some() {
            for formato in [Formato::Dxf, Formato::DxfR12] {
                let g = String::from_utf8_lossy(&gravar(&a.doc, formato).unwrap().bytes).replace("\r\n", "\n");
                let depois = g.split("$INSUNITS\n").nth(1).unwrap();
                assert_eq!(depois.lines().nth(1).unwrap().trim(), codigo);
            }
        }
    }
}

#[test]
fn abrir_nuvem_de_pontos_como_levantamento_topografico() {
    let csv = "E,N,Z\n0,0,10\n10,0,12\n10,10,14\n0,10,11\n5,5,15\n";
    let aberto = abrir(csv.as_bytes()).unwrap();
    assert_eq!(aberto.versao_dxf, None);
    assert!(!aberto.doc.entidades().is_empty());
    assert!(aberto.doc.camadas().iter().any(|c| c.nome == "TOPOGRAFIA_CURVAS_MESTRAS"));
    assert!(aberto.doc.camadas().iter().any(|c| c.nome == "TOPOGRAFIA_TIN"));
    assert_eq!(aberto.avisos.len(), 1);
    assert_eq!(aberto.avisos[0].chave, "aviso.nuvemCarregada");
}

#[test]
fn dxf_r12_avisa_que_a_espessura_de_linha_nao_e_gravada_e_o_fcdz_guarda() {
    // Camada TRILHO com 0,50 mm (370 = 50) vinda de um DXF R2000+, e uma linha nela.
    let dxf = "0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n0\nLAYER\n2\nTRILHO\n70\n0\n62\n7\n6\nCONTINUOUS\n370\n50\n0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n8\nTRILHO\n10\n0\n20\n0\n11\n10\n21\n0\n0\nENDSEC\n0\nEOF\n";
    let d = abrir(dxf.as_bytes()).unwrap().doc;
    let i = d.camadas().iter().position(|c| c.nome == "TRILHO").unwrap();
    assert_eq!(d.camadas()[i].espessura, Some(0.5));
    let g = gravar(&d, Formato::DxfR12).unwrap();
    assert!(g.avisos.iter().any(|m| m.chave == "aviso.espessuraNaoGravada" && m.vars.get("n").map(String::as_str) == Some("1")), "{:?}", g.avisos);
    let volta = abrir(&gravar(&d, Formato::Fcdz).unwrap().bytes).unwrap().doc;
    assert_eq!(volta.camadas()[i].espessura, Some(0.5), "o .fcdz guarda a espessura");
    // Sem espessura, sem aviso.
    let mut limpo = Documento::default();
    limpo.adicionar_linha(feathercad_core::geom::Ponto::novo(0.0, 0.0), feathercad_core::geom::Ponto::novo(1.0, 0.0));
    assert!(!gravar(&limpo, Formato::DxfR12).unwrap().avisos.iter().any(|m| m.chave == "aviso.espessuraNaoGravada"));
}

#[test]
fn image_le_o_arquivo_do_imagedef_e_o_tamanho_inteiro_e_volta_pelo_fcdz() {
    // 200 × 100 px, um pixel = 0,5 em U e 0,25 em V (inclinado); o IMAGEDEF (handle 2A) diz o arquivo.
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nIMAGE\n8\n0\n10\n3\n20\n4\n11\n0.5\n21\n0\n12\n0\n22\n0.25\n13\n200\n23\n100\n340\n2a\n0\nENDSEC\n0\nSECTION\n2\nOBJECTS\n0\nIMAGEDEF\n5\n2A\n1\n/tmp/planta.png\n10\n200\n20\n100\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    assert!(a.avisos.is_empty(), "{:?}", a.avisos);
    let esperada = Geometria::Imagem { origem: p(3.0, 4.0), u: p(100.0, 0.0), v: p(0.0, 25.0), arquivo: "/tmp/planta.png".into() };
    assert_eq!(geometrias(&a.doc), std::slice::from_ref(&esperada));
    let fcdz = gravar(&a.doc, Formato::Fcdz).unwrap();
    assert_eq!(geometrias(&abrir(&fcdz.bytes).unwrap().doc), [esperada]);
    // O DXF R12 não tem IMAGE: avisa em vez de sumir calado.
    let dxf = gravar(&a.doc, Formato::DxfR12).unwrap();
    assert!(dxf.avisos.iter().any(|m| m.chave == "aviso.imagemNaoGravada"), "{:?}", dxf.avisos);
}

// ---- consertos de 14/12/2026 ----

#[test]
fn preto_e_branco_puros_viram_o_aci_7() {
    assert_eq!(rgb_para_aci(0x000000), 7, "preto não é o vermelho escuro 18");
    assert_eq!(rgb_para_aci(0xFFFFFF), 7);
}

#[test]
fn arco_horario_no_contorno_da_hachura_liga_as_retas_vizinhas() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testes/amostras/clockwise_arcs_hatch.dxf");
    let a = abrir(&fs::read(raiz).unwrap()).unwrap();
    // A aresta `73 0` de centro `c` e raio 6 (50 = 14,48; 51 = 90) vai de −14,48° a −90°: da ponta da reta
    // (−236,84; 581,18) à da seguinte (−242,65; 576,68). É o quarto de baixo à direita do centro.
    let c = p(-242.6467529817549, 582.6831868166429);
    let mut do_arco = 0;
    for g in geometrias(&a.doc) {
        if let Geometria::Hachura { contornos, .. } = g {
            for v in contornos.iter().flatten().filter(|v| (v.p.distancia(c) - 6.0).abs() < 1e-6) {
                do_arco += 1;
                assert!(v.p.x > c.x - 0.01 && v.p.y < 581.19, "ponto do arco horário fora do lugar: {:?}", v.p);
            }
        }
    }
    assert!(do_arco >= 2, "{do_arco}");
}

#[test]
fn espaco_de_papel_que_nao_e_o_ativo_vira_aviso() {
    let dxf = "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\n*Paper_Space0\n10\n0\n20\n0\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n1\n21\n1\n0\nENDBLK\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n1\n21\n1\n0\nENDSEC\n0\nEOF\n";
    let a = abrir(dxf.as_bytes()).unwrap();
    assert_eq!(a.doc.entidades().len(), 1);
    assert!(a.avisos.iter().any(|m| m.chave == "aviso.espacoPapelIgnorado"), "{:?}", a.avisos);
}

#[test]
fn le_par_substituto_do_utf16_e_os_bytes_80_a_9f_do_cp1252() {
    let camada = |nome: &[u8]| {
        let mut d = b"0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n0\nLAYER\n2\n".to_vec();
        d.extend_from_slice(nome);
        d.extend_from_slice(b"\n62\n2\n0\nENDTAB\n0\nENDSEC\n0\nEOF\n");
        abrir(&d).unwrap().doc.camadas()[0].nome.clone()
    };
    assert_eq!(camada(b"A\\U+D83D\\U+DE00B"), "A\u{1F600}B");
    assert_eq!(camada(&[0x93, b'a', 0x94]), "\u{201C}a\u{201D}");
}

#[test]
fn fcdz_recusa_coordenada_que_nao_e_numero() {
    let mut d = Documento::default();
    d.adicionar_linha(p(0.0, 0.0), p(f64::NAN, 1.0));
    assert!(gravar(&d, Formato::Fcdz).is_err());
}

// ---- DXF R2004 (22/12/2026) ----

/// Um desenho com tudo o que o motor guarda: propriedades, camadas, grupo, papel, hachura com ilha e com padrão, imagem, bloco.
fn desenho_completo(imagem: &str) -> Documento {
    use feathercad_core::documento::{Espaco, LinhaDePadrao, Propriedades, TipoLinha, Unidade};
    let z = |x: f64, y: f64, z: f64, bulge: f64| Vertice { p: Ponto::novo3d(x, y, z), bulge };
    let props = Propriedades { espessura: Some(0.5), tipo_linha: Some(TipoLinha::Eixo), grupo: Some(1), ..Propriedades::default() };
    let quadrado = |a: f64, b: f64, bulge: f64| vec![v(a, a, 0.0), v(b, a, bulge), v(b, b, 0.0), v(a, b, 0.0)];
    let padrao = vec![LinhaDePadrao { angulo: 30.0, base: p(0.5, 0.25), dx: -1.5, dy: 2.0, tracos: vec![1.0, -0.5, 0.0, -0.5] }];
    let hachura = |contornos, padrao, nome: &str| Geometria::Hachura { contornos, padrao, nome: nome.into() };
    let formas = [
        Geometria::Linha { a: Ponto::novo3d(1.0, 2.0, 3.0), b: p(4.0, 5.0) },
        Geometria::Polilinha { vertices: vec![z(0.0, 0.0, 7.0, 0.5), z(9.0, 0.0, 7.0, 0.0)], fechada: true },
        Geometria::Polilinha { vertices: vec![z(0.0, 0.0, 1.0, 0.0), z(9.0, 0.0, 2.0, 0.0)], fechada: false },
        Geometria::Circulo { centro: Ponto::novo3d(1.0, 1.0, 4.0), raio: 2.0 },
        Geometria::Face3D { p1: p(0.0, 0.0), p2: p(1.0, 0.0), p3: Ponto::novo3d(1.0, 1.0, 1.0), p4: p(0.0, 1.0) },
        hachura(vec![quadrado(0.0, 9.0, 0.3), quadrado(3.0, 6.0, 0.0)], Vec::new(), "SOLID"),
        hachura(vec![quadrado(0.0, 9.0, 0.0)], Vec::new(), "SOLID"),
        hachura(vec![quadrado(0.0, 9.0, 0.0)], Vec::new(), ""),
        hachura(vec![quadrado(0.0, 9.0, 0.0), quadrado(3.0, 6.0, 0.0)], padrao, "ANSI31"),
        Geometria::Insercao { bloco: 0, ponto: p(5.0, 5.0), escala_x: 2.0, escala_y: -2.0, rotacao: 30.0 },
        Geometria::Imagem { origem: p(1.0, 1.0), u: p(8.0, 0.0), v: p(0.0, 4.0), arquivo: imagem.into() },
        Geometria::Texto { ponto: p(3.0, 4.0), altura: 2.0, rotacao: 45.0, conteudo: "Ø12 área 2^3".into(), h: AlinhaH::Centro, v: AlinhaV::Meio },
    ];
    let mut objetos: Vec<NovaEntidade> = formas.into_iter().map(nova).collect();
    objetos[0] = NovaEntidade { camada: 1, cor: Some(0x12_34_56), props: props.clone(), ..objetos[0].clone() };
    objetos[1].props = Propriedades { espessura: None, tipo_linha: None, grupo: Some(1), ..Propriedades::default() };
    objetos[2].cor = Some(0);
    objetos.push(NovaEntidade { espaco: Espaco::Layout("Layout 1".into()), props: Propriedades { grupo: Some(2), ..props.clone() }, ..nova(Geometria::Ponto { p: p(10.0, 10.0) }) });
    let dentro = NovaEntidade { cor: Some(0xAB_CD_EF), props: Propriedades { grupo: None, ..props }, ..nova(Geometria::Arco { centro: p(0.0, 0.0), raio: 3.0, inicio: 10.0, fim: 200.0 }) };
    let camadas = vec![
        Camada::nova("0", 0xFF_FF_FF),
        Camada { ligada: false, congelada: true, bloqueada: true, plotar: false, tipo_linha: TipoLinha::Oculta, espessura: Some(0.35), transparencia: 37, ..Camada::nova("Paredes ção", 0x01_02_03) },
    ];
    Documento::de_partes_com_blocos(camadas, 1, vec![Bloco { nome: "Porta é".into(), base: p(1.0, 2.0), entidades: vec![dentro] }], objetos).com_unidade(Some(Unidade::Metro))
}

#[test]
fn dxf_guarda_tudo_o_que_o_motor_tem_e_nao_avisa_nada() {
    // Um PNG de 16 × 8 pontos (só o cabeçalho, que é o que se lê).
    let imagem = pasta_de_teste("dxf-completo").join("planta.png");
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend([0, 0, 0, 16, 0, 0, 0, 8, 8, 2, 0, 0, 0]);
    fs::write(&imagem, png).unwrap();
    let d = desenho_completo(imagem.to_str().unwrap());
    let g = gravar(&d, Formato::Dxf).unwrap();
    assert!(g.avisos.is_empty(), "{:?}", g.avisos);
    let a = abrir(&g.bytes).unwrap();
    assert!(a.avisos.is_empty(), "{:?}", a.avisos);
    assert_mesmo_desenho(&a.doc, &d, "completo");
    let texto = String::from_utf8(g.bytes).unwrap();
    assert!(texto.contains("\nIMAGE\n") && texto.contains("\n13\n16\n23\n8\n"), "o tamanho em pontos é o do arquivo");
    // Sem o arquivo da imagem o tamanho é estimado, e avisa.
    let g = gravar(&desenho_completo("/nao/existe.png"), Formato::Dxf).unwrap();
    assert_eq!(chaves(&g.avisos), ["aviso.imagemSemArquivo"]);
    if let Some(saida) = std::env::var_os("DXF_COMPLETO") {
        fs::write(saida, gravar(&d, Formato::Dxf).unwrap().bytes).unwrap();
    }
}

#[test]
fn handles_do_dxf_sao_unicos_e_todo_dono_existe() {
    for d in [desenho_completo("x.png"), desenho_com_layouts()] {
        let texto = String::from_utf8(gravar(&d, Formato::Dxf).unwrap().bytes).unwrap();
        let linhas: Vec<&str> = texto.lines().collect();
        let (mut handles, mut ponteiros, mut semente) = (std::collections::BTreeSet::new(), Vec::new(), 0);
        let (mut antes, mut tipo) = ("", "");
        for par in linhas.chunks(2) {
            let hex = || u64::from_str_radix(par[1], 16).unwrap();
            match par[0] {
                "0" => tipo = par[1],
                "5" if antes == "$HANDSEED" => semente = hex(),
                "5" | "105" => assert!(handles.insert(hex()), "handle {} repetido", par[1]),
                // Na LAYER o 390 é o estilo de plotagem; o 340 do BLOCK_RECORD de um bloco comum é 0 (sem layout).
                "330" | "340" | "350" | "360" | "390" => ponteiros.push((tipo, hex())),
                _ => {}
            }
            antes = par[1];
        }
        for (tipo, h) in ponteiros {
            assert!(h == 0 || handles.contains(&h), "{tipo} aponta para {h:X}, que não existe");
        }
        assert!(semente > *handles.last().unwrap(), "$HANDSEED passa do maior handle");
    }
}

#[test]
fn o_que_o_dxf_nao_guarda_vira_aviso() {
    use feathercad_core::documento::Propriedades;
    let grossa = |mm| NovaEntidade { props: Propriedades { espessura: Some(mm), ..Default::default() }, ..nova(Geometria::Ponto { p: p(0.0, 0.0) }) };
    let agrupada = NovaEntidade { props: Propriedades { grupo: Some(3), ..Default::default() }, ..nova(Geometria::Ponto { p: p(0.0, 0.0) }) };
    let curva_3d = nova(Geometria::Polilinha { vertices: vec![v(0.0, 0.0, 0.5), Vertice { p: Ponto::novo3d(1.0, 0.0, 1.0), bulge: 0.0 }], fechada: false });
    let bloco = Bloco { nome: "B".into(), base: p(0.0, 0.0), entidades: vec![agrupada] };
    let mut d = Documento::de_partes_com_blocos(Vec::new(), 0, vec![bloco], vec![grossa(0.25), grossa(0.77), curva_3d]);
    d.layouts_mut()[0].nome = "Prancha".into();
    let g = gravar(&d, Formato::Dxf).unwrap();
    assert_eq!(chaves(&g.avisos), ["aviso.grupoNaoGravado", "aviso.espessuraAproximada", "aviso.arco3dNaoGravado"]);
    assert!(g.avisos.iter().all(|m| m.vars["n"] == "1"), "{:?}", g.avisos);
    assert_eq!(abrir(&g.bytes).unwrap().doc.entidades()[1].props.espessura, Some(0.8));
}

/// O que se perderia ao regravar um DXF de fora por cima e não aparece em nenhuma entidade: definições, layouts, grupos.
#[test]
fn definicoes_layouts_e_grupos_do_arquivo_que_nao_ficam_viram_aviso() {
    let arquivo = |tabelas: &str, objetos: &str| {
        let t = |s: &str| s.split('|').filter(|t| !t.is_empty()).map(|t| t.replacen(' ', "\n", 1) + "\n").collect::<String>();
        let dxf = t(&format!("0 SECTION|2 TABLES|{tabelas}|0 ENDSEC|0 SECTION|2 ENTITIES|0 LINE|5 a1|8 0|10 0|20 0|11 1|21 1|0 LINE|5 A2|8 0|10 0|20 0|11 1|21 1|0 ENDSEC|0 SECTION|2 OBJECTS|{objetos}|0 ENDSEC|0 EOF"));
        abrir(dxf.as_bytes()).unwrap()
    };
    let fabrica = arquivo(
        "0 STYLE|2 Standard|3 txt|0 STYLE|2 Annotative|0 DIMSTYLE|2 ISO-25|0 LTYPE|2 ByLayer|0 LTYPE|2 Continuous|0 LAYER|2 0|70 0|62 7|1001 AcCmTransparency|1071 33554559",
        "0 DICTIONARY|5 C|0 MATERIAL|5 D|0 LAYOUT|2 none_device|100 AcDbLayout|1 Model|0 LAYOUT|100 AcDbLayout|1 Layout2|0 GROUP|70 1|71 1|340 A1|340 a2",
    );
    assert!(fabrica.avisos.is_empty(), "{:?}", fabrica.avisos);
    assert_eq!(fabrica.doc.camadas()[0].transparencia, 50);
    assert!(fabrica.doc.entidades().iter().all(|e| e.props.grupo == Some(1)), "o grupo é lido");
    for (tabelas, objetos, chave) in [
        ("0 STYLE|2 Standard|3 arial.ttf", "", "aviso.definicoesIgnoradas"),
        ("0 DIMSTYLE|2 Obra", "", "aviso.definicoesIgnoradas"),
        ("0 LTYPE|2 GAS", "", "aviso.definicoesIgnoradas"),
        ("", "0 SORTENTSTABLE", "aviso.definicoesIgnoradas"),
        ("", "0 LAYOUT|100 AcDbLayout|1 Prancha A1", "aviso.layoutIgnorado"),
        ("", "0 LAYOUT|2 DWG To PDF.pc3|100 AcDbLayout|1 Layout1", "aviso.layoutIgnorado"),
        ("", "0 GROUP|70 0|71 1|340 A1", "aviso.grupoIgnorado"),
        ("0 LAYER|2 0|70 0|62 7|1001 AcAecLayerStandard|1000 x", "", "aviso.dadosExtras"),
    ] {
        assert_eq!(chaves(&arquivo(tabelas, objetos).avisos), [chave], "{tabelas} {objetos}");
    }
}

/// O papel ativo de um arquivo em pés ou metros, com margem de impressora: a folha tem o canto em (-5, -7) nas coordenadas dele.
#[test]
fn layout_do_arquivo_e_montado_com_as_janelas_dele() {
    use feathercad_core::documento::Espaco;
    let t = |s: &str| s.split('|').filter(|t| !t.is_empty()).map(|t| t.replacen(' ', "\n", 1) + "\n").collect::<String>();
    let folha = "0 VIEWPORT|330 1B|100 AcDbEntity|67 1|8 0|10 0|20 0|40 900|41 600|69 1|12 0|22 0|45 600";
    let janela = |extra: &str| format!("0 VIEWPORT|102 {{ACAD_REACTORS|330 FF|102 }}|330 1b|100 AcDbEntity|67 1|8 0|100 AcDbViewport|10 195|20 143|40 200|41 100|68 2|69 2|12 30|22 40|17 1000|27 0|45 10|90 16384{extra}");
    let abrir_com = |janelas: &str, limites: &str| {
        let dxf = t(&format!(
            "0 SECTION|2 HEADER|9 $INSUNITS|70 6|0 ENDSEC|0 SECTION|2 ENTITIES|0 LINE|67 1|8 0|10 -5|20 -7|11 5|21 -7|0 LINE|8 0|10 0|20 0|11 9|21 0|{folha}|{janelas}|0 ENDSEC|\
             0 SECTION|2 OBJECTS|0 LAYOUT|100 AcDbPlotSettings|2 none_device|44 297|45 420|72 1|73 1|100 AcDbLayout|1 Prancha|{limites}|330 1B|0 ENDSEC|0 EOF"
        ));
        abrir(dxf.as_bytes()).unwrap()
    };
    let limites = "10 -5|20 -7|11 415|21 290";
    let a = abrir_com(&janela(""), limites);
    assert!(a.avisos.is_empty() && !a.doc.sujo(), "{:?}", a.avisos);
    let [l] = a.doc.layouts() else { panic!("{:?}", a.doc.layouts()) };
    assert_eq!((l.nome.as_str(), l.papel.as_str(), l.largura_mm, l.altura_mm), ("Prancha", "A3", 420.0, 297.0));
    let [v] = &l.viewports[..] else { panic!("{l:?}") };
    // 10 m de altura em 100 mm = 1:100; o alvo soma no centro da vista.
    assert_eq!((v.centro_papel, v.largura_papel, v.altura_papel), (p(200.0, 150.0), 200.0, 100.0));
    assert_eq!((v.centro_modelo, v.escala_modelo, v.bloqueada), (p(1030.0, 40.0), 100.0, true));
    // O que é de papel acompanha a folha; o Modelo não se mexe.
    assert_eq!(a.doc.entidades()[0].espaco, Espaco::Layout("Prancha".into()));
    assert_eq!(geometrias(&a.doc), [Geometria::Linha { a: p(0.0, 0.0), b: p(10.0, 0.0) }, Geometria::Linha { a: p(0.0, 0.0), b: p(9.0, 0.0) }]);
    let g = gravar(&a.doc, Formato::Dxf).unwrap();
    assert!(g.avisos.is_empty(), "{:?}", g.avisos);
    assert_eq!(abrir(&g.bytes).unwrap().doc.layouts(), a.doc.layouts());
    // O que não dá para mostrar como é fica como antes, com aviso: girada, recortada, desligada, com camada congelada só nela…
    for extra in ["|51 30", "|90 65536", "|68 0", "|331 A1"] {
        let j = if extra.starts_with("|51") || extra.starts_with("|331") { janela(extra) } else { janela("").replace(if extra.starts_with("|90") { "|90 16384" } else { "|68 2" }, extra) };
        let a = abrir_com(&j, limites);
        assert!(chaves(&a.avisos).contains(&"aviso.entidadesIgnoradas"), "{extra}: {:?}", a.avisos);
        assert_eq!((a.doc.layouts().len(), &a.doc.entidades()[0].espaco), (2, &Espaco::Layout("Layout 1".into())), "{extra}");
    }
    // … e também quando os limites não são a folha.
    assert_eq!(abrir_com(&janela(""), "10 0|20 0|11 12|21 9").doc.layouts().len(), 2);
    // Uma que dá e outra que não: a que não dá é avisada.
    let a = abrir_com(&format!("{}|{}", janela(""), janela("|51 30")), limites);
    assert_eq!((a.doc.layouts()[0].viewports.len(), chaves(&a.avisos)), (1, vec!["aviso.entidadesIgnoradas"]));
}

/// O que fica de fora com efeito no desenho diz qual é o efeito, solto ou dentro de bloco, uma vez só.
#[test]
fn mascara_regiao_e_objeto_colado_tem_aviso_proprio() {
    let tres = "0\nWIPEOUT\n8\n0\n0\nREGION\n8\n0\n0\nOLE2FRAME\n8\n0\n";
    let dxf = format!("0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nB\n10\n0\n20\n0\n{tres}0\nENDBLK\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{tres}0\nENDSEC\n0\nEOF\n");
    let a = abrir(dxf.as_bytes()).unwrap();
    assert_eq!(chaves(&a.avisos), ["aviso.mascaraIgnorada", "aviso.objetoColadoIgnorado", "aviso.regiaoIgnorada"]);
    assert!(a.avisos.iter().all(|m| m.vars["n"] == "2"), "{:?}", a.avisos);
}

/// Um SAB mínimo: cada registro é uma lista de campos já em bytes.
fn sab(registros: &[Vec<Vec<u8>>]) -> String {
    let mut b = b"ASM BinaryFile4".to_vec();
    b.extend([0u8; 16]);
    for r in registros {
        b.extend(r.iter().flatten());
        b.push(17);
    }
    b.extend(b"\x0e\x03End\x0e\x02of\x0e\x03ASM\x0d\x04data");
    b.iter().map(|b| format!("{b:02X}")).collect()
}

/// A `REGION` do R2013+: o contorno vem da seção ACDSDATA, em arcos exatos, retas e NURBS; o que não se lê fica com o aviso.
#[test]
fn regiao_sai_com_o_contorno_dela() {
    let nome = |s: &str| [&[13, s.len() as u8], s.as_bytes()].concat();
    let r = |n: i32| [&[12u8][..], &n.to_le_bytes()].concat();
    let i = |n: i32| [&[4u8][..], &n.to_le_bytes()].concat();
    let d = |n: f64| [&[6u8][..], &n.to_le_bytes()].concat();
    let v = |x: f64, y: f64, z: f64| [&[19u8][..], &x.to_le_bytes(), &y.to_le_bytes(), &z.to_le_bytes()].concat();
    let base = |s: &str, resto: Vec<Vec<u8>>| [vec![nome(s), r(-1), i(-1), r(-1)], resto].concat();
    let coedge = |prox: i32, aresta: i32| base("coedge", vec![r(prox), r(prox), r(-1), r(aresta), vec![11], r(1)]);
    let edge = |a: i32, t0: f64, b: i32, t1: f64, curva: i32| base("edge", vec![r(a), d(t0), r(b), d(t1), r(2), r(curva), vec![11]]);
    let vertice = |p: i32| base("vertex", vec![r(4), i(2), r(p)]);
    let ponto = |x: f64, y: f64| base("point", vec![v(x, y, 0.0)]);
    let pi = std::f64::consts::PI;
    // Círculo de raio 2 em (10, 5): duas metades, com a normal para baixo.
    let elipse = || base("ellipse", vec![v(10.0, 5.0, 0.0), v(0.0, 0.0, -1.0), v(2.0, 0.0, 0.0), d(1.0)]);
    let circulo = sab(&[
        vec![nome("asmheader")], base("loop", vec![r(-1), r(2), r(-1)]), coedge(3, 4), coedge(2, 5),
        edge(6, 0.0, 7, pi, 8), edge(7, pi, 6, 2.0 * pi, 8), vertice(9), vertice(10), elipse(), ponto(12.0, 5.0), ponto(8.0, 5.0),
    ]);
    // Meia-lua: uma reta e uma NURBS quadrática de (0,0) a (4,0) com o meio puxado para (2,4); a aresta dela vem ao contrário.
    let nubs = base("intcurve", vec![nome("nubs"), i(2), i(0), i(2), d(0.0), i(2), d(1.0), i(2),
        d(0.0), d(0.0), d(0.0), d(2.0), d(4.0), d(0.0), d(4.0), d(0.0), d(0.0)]);
    let lua = |curva: Vec<Vec<u8>>| sab(&[
        vec![nome("asmheader")], base("loop", vec![r(-1), r(2), r(-1)]), coedge(3, 4), coedge(2, 5),
        edge(6, 0.0, 7, 4.0, 8), edge(6, 0.0, 7, 1.0, 11), vertice(9), vertice(10),
        base("straight", vec![v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0)]), ponto(0.0, 0.0), ponto(4.0, 0.0), curva,
    ]);
    let abrir_com = |dados: &str| {
        let pedacos: String = dados.as_bytes().chunks(254).map(|p| format!("310\n{}\n", std::str::from_utf8(p).unwrap())).collect();
        abrir(format!("0\nSECTION\n2\nENTITIES\n0\nREGION\n5\n1ab\n8\n0\n0\nENDSEC\n0\nSECTION\n2\nACDSDATA\n0\nACDSRECORD\n320\n1AB\n{pedacos}0\nENDSEC\n0\nEOF\n").as_bytes()).unwrap()
    };
    let area = |a: &feathercad_io::Aberto| {
        let [e] = a.doc.entidades() else { panic!("{:?}", a.avisos) };
        let Geometria::Polilinha { vertices, fechada: true } = &e.geometria else { panic!("{e:?}") };
        let n = vertices.len();
        (0..n).map(|k| {
            let (a, b) = (vertices[k], vertices[(k + 1) % n].p);
            let (corda, ang) = ((b.x - a.p.x).hypot(b.y - a.p.y), 4.0 * a.bulge.atan());
            let raio = if ang == 0.0 { 0.0 } else { corda / 2.0 / (ang / 2.0).sin() };
            (a.p.x * b.y - b.x * a.p.y) / 2.0 + raio * raio * (ang - ang.sin()) / 2.0
        }).sum::<f64>().abs()
    };
    let a = abrir_com(&circulo);
    assert!((area(&a) - 4.0 * pi).abs() < 1e-9, "{}", area(&a));
    assert_eq!(chaves(&a.avisos), ["aviso.convertidos"]);
    let a = abrir_com(&lua(nubs));
    assert!((area(&a) - 16.0 / 3.0).abs() < 0.02, "{}", area(&a));
    // Curva que não se conhece, dado cortado: fica de fora, com o aviso.
    for ruim in [lua(base("helix", vec![])), circulo[..circulo.len() / 2].to_string(), "ZZ".into()] {
        let a = abrir_com(&ruim);
        assert_eq!((a.doc.entidades().len(), chaves(&a.avisos)), (0, vec!["aviso.regiaoIgnorada"]));
    }
}

/// Um `WIPEOUT` retangular, com o handle `h`: vetores de um pixel de tamanho 1, imagem de 100 x 100, `extra` com `|` entre as tags.
fn wipeout(h: &str, x: f64, y: f64, l: f64, a: f64, extra: &str) -> String {
    let (x1, y1) = (x + l - 0.5, 99.5 - y - a);
    format!("0\nWIPEOUT\n5\n{h}\n8\n0\n100\nAcDbWipeout\n10\n0\n20\n0\n11\n1\n21\n0\n12\n0\n22\n1\n13\n100\n23\n100\n70\n7\n280\n1\n71\n1\n91\n2\n14\n{}\n24\n{}\n14\n{x1}\n24\n{y1}\n{}", x - 0.5, 99.5 - y, extra.replace('|', "\n"))
}

fn linha_com_handle(h: &str, y: f64) -> String {
    format!("0\nLINE\n5\n{h}\n8\n0\n10\n0\n20\n{y}\n11\n9\n21\n{y}\n")
}

/// Uma tabela de ordem: os pares (entidade, handle de ordenação).
fn sortents(pares: &[(&str, &str)]) -> String {
    let pares: String = pares.iter().map(|(e, h)| format!("331\n{e}\n5\n{h}\n")).collect();
    format!("0\nSORTENTSTABLE\n5\nFF\n330\n1F\n100\nAcDbSortentsTable\n330\n1F\n{pares}")
}

fn com_blocos_e_objetos(blocos: &str, entidades: &str, objetos: &str) -> feathercad_io::Aberto {
    abrir(format!("0\nSECTION\n2\nBLOCKS\n{blocos}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entidades}0\nENDSEC\n0\nSECTION\n2\nOBJECTS\n{objetos}0\nENDSEC\n0\nEOF\n").as_bytes()).unwrap()
}

/// `M` a máscara, `T` um texto, `I` uma inserção e o Y de cada linha, na ordem de desenho.
fn ordem<'a>(g: impl Iterator<Item = &'a Geometria>) -> String {
    g.map(|g| match g {
        Geometria::Linha { a, .. } => format!("{}", a.y),
        g if g.eh_mascara() => "M".into(),
        Geometria::Texto { .. } => "T".into(),
        Geometria::Insercao { .. } => "I".into(),
        _ => "?".into(),
    })
    .collect::<Vec<_>>()
    .join(" ")
}

#[test]
fn o_objeto_invisivel_fica_de_fora_com_as_partes_dele_no_desenho_e_no_bloco() {
    let pecas = "0|LINE|8|0|60|1|10|0|20|0|11|1|21|1|0|POLYLINE|8|0|60|1|66|1|0|VERTEX|8|0|10|0|20|0|0|VERTEX|8|0|10|1|20|0|0|SEQEND|0|LINE|8|0|60|0|10|0|20|5|11|9|21|5|".replace('|', "\n");
    let a = com_blocos_e_objetos(&format!("0\nBLOCK\n2\nB\n10\n0\n20\n0\n{pecas}0\nENDBLK\n"), &pecas, "");
    assert_eq!((a.doc.entidades().len(), a.doc.blocos()[0].entidades.len()), (1, 1));
    assert_eq!(chaves(&a.avisos), ["aviso.invisivelIgnorado"]);
    assert_eq!(a.avisos[0].vars.get("n").map(String::as_str), Some("4"));
}

#[test]
fn o_wipeout_entra_como_mascara_no_lugar_certo_e_o_que_nao_cobre_por_dentro_fica_de_fora() {
    let a = com_blocos_e_objetos("", &wipeout("A", 10.0, 20.0, 30.0, 5.0, ""), "");
    assert_eq!(chaves(&a.avisos), [""; 0]);
    let Geometria::Hachura { contornos, .. } = &a.doc.entidades()[0].geometria else { panic!() };
    assert_eq!(contornos[0].iter().map(|v| (v.p.x, v.p.y)).collect::<Vec<_>>(), [(10.0, 20.0), (40.0, 20.0), (40.0, 25.0), (10.0, 25.0)]);
    // Escondida no arquivo: não cobria nada, então o aviso é outro.
    let a = com_blocos_e_objetos("", &wipeout("A", 10.0, 20.0, 30.0, 5.0, "").replacen("8\n0\n", "8\n0\n60\n1\n", 1), "");
    assert_eq!((a.doc.entidades().len(), chaves(&a.avisos)), (0, vec!["aviso.invisivelIgnorado"]));
    // Invertida ou sem área: esconderia o que deve aparecer.
    let a = com_blocos_e_objetos("", &wipeout("A", 10.0, 20.0, 30.0, 5.0, "290|1|"), "");
    assert_eq!((a.doc.entidades().len(), chaves(&a.avisos)), (0, vec!["aviso.mascaraIgnorada"]));
    for (de, para) in [("280\n1", "280\n0"), ("70\n7", "70\n6"), ("14\n39.5", "14\n9.5")] {
        let w = wipeout("A", 10.0, 20.0, 30.0, 5.0, "");
        assert!(w.contains(de));
        let a = com_blocos_e_objetos("", &w.replacen(de, para, 1), "");
        assert_eq!((a.doc.entidades().len(), chaves(&a.avisos)), (0, vec!["aviso.mascaraIgnorada"]), "{para:?}");
    }
}

/// O `SORTENTSTABLE` manda na ordem do modelo e na de cada bloco; quem não está nele usa o próprio handle.
#[test]
fn a_ordem_de_desenho_do_arquivo_vale_no_modelo_e_no_bloco() {
    let bloco = |nome: &str, dentro: &str| format!("0\nBLOCK\n2\n{nome}\n10\n0\n20\n0\n{dentro}0\nENDBLK\n");
    let tres = |a: &str, b: &str, m: &str| format!("{}{}{}", linha_com_handle(a, 1.0), linha_com_handle(b, 2.0), wipeout(m, 0.0, 0.0, 9.0, 9.0, ""));
    let blocos = bloco("COM", &tres("20", "21", "22")) + &bloco("SEM", &tres("32", "31", "30"));
    // No modelo a máscara (12) vai para o fundo e a linha 10 para cima dela; no bloco, só a linha 20 sobe.
    let tabelas = sortents(&[("10", "12"), ("12", "10")]) + &sortents(&[("20", "22"), ("22", "20")]);
    let a = com_blocos_e_objetos(&blocos, &tres("10", "11", "12"), &tabelas);
    assert_eq!(chaves(&a.avisos), [""; 0], "a ordem não se perde mais");
    assert_eq!(ordem(a.doc.entidades().iter().map(|e| &e.geometria)), "M 2 1");
    let do_bloco = |i: usize| ordem(a.doc.blocos()[i].entidades.iter().map(|n| &n.geometria));
    assert_eq!(do_bloco(0), "M 2 1");
    assert_eq!(do_bloco(1), "1 2 M", "sem tabela, vale a ordem do arquivo");
    // 0 = por cima de tudo, e o atributo acompanha a inserção dele: a máscara de dentro do bloco não o esconde.
    let insercao = "0\nINSERT\n5\n40\n8\n0\n66\n1\n2\nCOM\n10\n0\n20\n0\n0\nATTRIB\n5\n9\n8\n0\n10\n1\n20\n1\n40\n1\n1\nTAG\n0\nSEQEND\n5\n42\n8\n0\n";
    let a = com_blocos_e_objetos(&blocos, &format!("{}{insercao}{}", linha_com_handle("50", 1.0), linha_com_handle("51", 2.0)), &sortents(&[("50", "0"), ("40", "60")]));
    assert_eq!(ordem(a.doc.entidades().iter().map(|e| &e.geometria)), "2 I T 1");
    // Sem máscara no desenho a ordem não muda nada, e o aviso continua.
    let linhas = linha_com_handle("10", 1.0) + &linha_com_handle("11", 2.0);
    let a = com_blocos_e_objetos("", &linhas, &sortents(&[("10", "11"), ("11", "10")]));
    assert_eq!((ordem(a.doc.entidades().iter().map(|e| &e.geometria)).as_str(), chaves(&a.avisos)), ("1 2", vec!["aviso.definicoesIgnoradas"]));
}

/// Vai e volta com a ordem e o contorno; o R12, que não tem WIPEOUT, avisa.
#[test]
fn a_mascara_vai_e_volta_no_dxf_e_no_fcdz() {
    let bloco = format!("0\nBLOCK\n2\nB\n10\n0\n20\n0\n{}{}0\nENDBLK\n", wipeout("20", 1.0, 2.0, 3.0, 4.0, ""), linha_com_handle("21", 3.0));
    let insercao = "0\nINSERT\n5\n13\n8\n0\n2\nB\n10\n50\n20\n50\n41\n2\n42\n2\n50\n30\n";
    let a = com_blocos_e_objetos(&bloco, &format!("{}{}{}{insercao}", linha_com_handle("10", 1.0), wipeout("11", 10.0, 20.0, 30.0, 5.0, ""), linha_com_handle("12", 2.0)), "").doc;
    let contornos = |d: &Documento| -> Vec<Vec<(i64, i64)>> {
        let em_milesimos = |v: f64| (v * 1000.0).round() as i64;
        d.entidades().iter().map(|e| &e.geometria).chain(d.blocos().iter().flat_map(|b| &b.entidades).map(|n| &n.geometria))
            .filter_map(|g| if let Geometria::Hachura { contornos, .. } = g { Some(contornos[0].iter().map(|v| (em_milesimos(v.p.x), em_milesimos(v.p.y))).collect()) } else { None })
            .collect()
    };
    assert_eq!(contornos(&a).len(), 2);
    for formato in [Formato::Dxf, Formato::Fcdz] {
        let g = gravar(&a, formato).unwrap();
        assert_eq!(chaves(&g.avisos), [""; 0], "{formato:?}");
        let b = abrir(&g.bytes).unwrap();
        assert_eq!(chaves(&b.avisos), [""; 0], "{formato:?}");
        assert_eq!(ordem(b.doc.entidades().iter().map(|e| &e.geometria)), "1 M 2 I", "{formato:?}");
        assert_eq!(ordem(b.doc.blocos()[0].entidades.iter().map(|n| &n.geometria)), "M 3", "{formato:?}");
        assert_eq!(contornos(&b.doc), contornos(&a), "{formato:?}");
    }
    // Uma versão que não a conhece recusa o `.fcdz`, em vez de mostrar uma área cheia.
    let bytes = gravar(&a, Formato::Fcdz).unwrap().bytes;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let manifesto = std::io::read_to_string(z.by_name("manifest.json").unwrap()).unwrap();
    assert!(manifesto.contains("\"formato\": 3"), "{manifesto}");
    let r12 = gravar(&a, Formato::DxfR12).unwrap();
    assert!(r12.avisos.iter().any(|m| m.chave == "aviso.mascaraNaoGravada" && m.vars["n"] == "2"), "{:?}", r12.avisos);
}

/// Um `.fcdz` com o manifesto e o desenho dados.
fn fcdz(formato: u32, desenho: &str) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (nome, dados) in [("manifest.json", format!(r#"{{"aplicativo":"feathercad","formato":{formato}}}"#)), ("data/desenho.json", desenho.to_string())] {
        z.start_file(nome, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, dados.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn formato_do(bytes: &[u8]) -> u64 {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let m: serde_json::Value = serde_json::from_reader(z.by_name("manifest.json").unwrap()).unwrap();
    m["formato"].as_u64().unwrap()
}

#[test]
fn fcdz_guarda_os_layouts_e_so_ai_as_versoes_anteriores_o_recusam() {
    let mut d = Documento::default();
    d.adicionar_linha(Ponto::novo(0.0, 0.0), Ponto::novo(10.0, 0.0));
    assert_eq!(formato_do(&gravar(&d, Formato::Fcdz).unwrap().bytes), 1, "sem nada no papel, a versão anterior continua abrindo");
    d.layout_novo("Prancha 1", "A3", true).unwrap();
    d.abrir_aba(Some("Prancha 1"));
    d.adicionar_linha(Ponto::novo(5.0, 5.0), Ponto::novo(95.0, 5.0));
    let bytes = gravar(&d, Formato::Fcdz).unwrap().bytes;
    assert_eq!(formato_do(&bytes), 2, "a versão anterior diz que é de uma mais nova em vez de misturar o papel no desenho");
    let a = abrir(&bytes).unwrap();
    assert!(a.avisos.is_empty() && a.doc.aba().is_none());
    assert_eq!((a.doc.layouts(), a.doc.entidades()), (d.layouts(), d.entidades()));
    // Em pés, mesmo sem papel: a versão anterior abriria como "sem unidade".
    let pes = Documento::default().com_unidade(Some(feathercad_core::documento::Unidade::Pe));
    assert_eq!(formato_do(&gravar(&pes, Formato::Fcdz).unwrap().bytes), 3);
}

#[test]
fn fcdz_de_antes_do_papel_abre_com_tudo_no_modelo() {
    let vp = r#"{"id":1,"centro_papel":{"x":148.5,"y":105},"largura_papel":250,"altura_papel":170,"centro_modelo":{"x":0,"y":0},"escala_modelo":1,"ativa":true,"bloqueada":false}"#;
    let layout = |n: &str| format!(r#"{{"nome":"{n}","papel":"A4","largura_mm":297,"altura_mm":210,"viewports":[{vp}],"viewport_ativa":1}}"#);
    let linha = |espaco: &str| format!(r#"{{"camada":0,"cor":null{espaco},"tipo":"linha","a":{{"x":0,"y":0}},"b":{{"x":9000,"y":0}}}}"#);
    let desenho = format!(
        r#"{{"camadas":[{{"nome":"0","cor":16777215,"ligada":true}}],"camada_atual":0,"layouts":[{},{}],"entidades":[{},{}]}}"#,
        layout("Layout 1"),
        layout("Layout 2"),
        linha(""),
        linha(r#","espaco":{"layout":"Layout 1"}"#)
    );
    let a = abrir(&fcdz(1, &desenho)).unwrap();
    assert_eq!(chaves(&a.avisos), ["aviso.papelNoModelo"]);
    assert!(a.doc.entidades().iter().all(|e| a.doc.visivel(e)), "nada some do desenho");
    assert!(a.doc.papel_de_fabrica(), "as viewports de fábrica viram automáticas");
    // Num arquivo novo a mesma linha é do papel, e 1:1 na origem é uma escolha.
    let a = abrir(&fcdz(2, &desenho)).unwrap();
    assert!(a.avisos.is_empty() && !a.doc.visivel(&a.doc.entidades()[1]));
    assert!(!a.doc.layouts()[0].viewports[0].automatica());
    // Medida impossível, nome repetido e objeto de layout que não veio: conserta e não perde nada.
    let ruim = desenho.replacen("\"largura_mm\":297", "\"largura_mm\":-1", 1).replace("Layout 2", "layout 1").replacen("\"largura_papel\":250", "\"largura_papel\":0", 1).replace(r#"{"layout":"Layout 1"}"#, r#"{"layout":"Sumiu"}"#);
    let d = abrir(&fcdz(2, &ruim)).unwrap().doc;
    assert_eq!(d.layouts().iter().map(|l| (l.nome.as_str(), l.largura_mm, l.viewports.len())).collect::<Vec<_>>(), [("Layout 1", 297.0, 0), ("layout 1 (2)", 297.0, 1), ("Sumiu", 297.0, 1)]);
}

/// Três layouts: um com janela automática e outra de escala fixa e travada, um sem janela nenhuma, um com nome acentuado; com
/// objetos do mesmo grupo em papéis diferentes.
fn desenho_com_layouts() -> Documento {
    use feathercad_core::documento::{Espaco, InfoLayout, Propriedades, Unidade, Viewport};
    let no = |espaco: Option<&str>, x: f64| NovaEntidade {
        espaco: espaco.map_or(Espaco::Modelo, |n| Espaco::Layout(n.into())),
        props: Propriedades { grupo: Some(1), ..Propriedades::default() },
        ..nova(Geometria::Linha { a: p(x, 0.0), b: p(x + 10.0, 20.0) })
    };
    let objetos = vec![no(Some("Planta é"), 1.0), no(None, 2.0), no(Some("Vazio"), 3.0), no(Some("Corte"), 4.0), no(Some("Planta é"), 5.0), no(None, 6.0), no(Some("Corte"), 7.0)];
    let mut d = Documento::de_partes_com_blocos(Vec::new(), 0, Vec::new(), objetos).com_unidade(Some(Unidade::Metro));
    let mut planta = InfoLayout::novo("Planta é", "A1", 841.0, 594.0);
    let mut fixa = Viewport::nova(2, (p(500.0, 100.0), p(700.0, 200.0)));
    (fixa.centro_modelo, fixa.escala_modelo, fixa.bloqueada) = (p(3.5, 7.25), 75.0, true);
    planta.viewports.push(fixa);
    let mut vazio = InfoLayout::novo("Vazio", "A4", 210.0, 297.0);
    (vazio.viewports, vazio.viewport_ativa) = (Vec::new(), None);
    let mut corte = InfoLayout::novo("Corte", "A3", 420.0, 297.0);
    corte.viewports[0].centro_modelo = p(1.0, 2.0);
    corte.viewports[0].escala_modelo = 0.5;
    *d.layouts_mut() = vec![planta, vazio, corte];
    d
}

#[test]
fn os_layouts_vao_e_voltam_no_dxf() {
    use feathercad_core::documento::Espaco;
    let d = desenho_com_layouts();
    let g = gravar(&d, Formato::Dxf).unwrap();
    assert!(g.avisos.is_empty(), "{:?}", g.avisos);
    let a = abrir(&g.bytes).unwrap();
    assert!(a.avisos.is_empty() && !a.doc.sujo(), "{:?}", a.avisos);
    assert_eq!(a.doc.layouts(), d.layouts());
    assert_eq!(a.doc.camadas().len(), 1, "a camada das molduras não vira camada do desenho");
    let do_espaco = |d: &Documento, e: &Espaco| d.entidades().iter().filter(|x| x.espaco == *e).map(|x| x.geometria.clone()).collect::<Vec<_>>();
    for e in ["Planta é", "Vazio", "Corte"].map(|n| Espaco::Layout(n.into())).into_iter().chain([Espaco::Modelo]) {
        assert_eq!(do_espaco(&a.doc, &e), do_espaco(&d, &e), "{e:?}");
        assert!(!do_espaco(&a.doc, &e).is_empty());
    }
    // De novo, a partir do que foi lido: não se desgasta.
    let b = abrir(&gravar(&a.doc, Formato::Dxf).unwrap().bytes).unwrap();
    assert_eq!(b.doc.layouts(), d.layouts());

    // A escala mudada noutro programa vale mais que a marca de automática.
    let texto = String::from_utf8(g.bytes.clone()).unwrap();
    let ativo = texto.find("\nENTITIES\n").unwrap();
    let janela = ativo + texto[ativo..].find("\n69\n2\n").unwrap();
    let altura = janela + texto[janela..].find("\n45\n").unwrap() + 4;
    let mudado = format!("{}123.5{}", &texto[..altura], &texto[altura + texto[altura..].find('\n').unwrap()..]);
    assert!(!abrir(mudado.as_bytes()).unwrap().doc.layouts()[0].viewports[0].automatica());

    // O desenho sem nada no papel sai como sempre saiu, sem janelas.
    let simples = String::from_utf8(gravar(&desenho(), Formato::Dxf).unwrap().bytes).unwrap();
    assert!(!simples.contains("VIEWPORT\n") && !simples.contains("FEATHERCAD"));
    if let Some(saida) = std::env::var_os("DXF_LAYOUTS") {
        fs::write(saida, g.bytes).unwrap();
    }
}

/// Um OLE2FRAME mínimo: um EMF cujo único desenho mostra a linha de baixo de um PNG de 2 × 2.
fn colado(desenhos: usize) -> String {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_fn(2, 2, |x, y| image::Rgba([if y == 1 { 200 } else { 0 }, x as u8, 0, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let mut b: Vec<u8> = [1i32, 108, 0, 0, 100, 50, 0, 0, 0, 0].iter().flat_map(|n| n.to_le_bytes()).collect();
    b.extend(b" EMF");
    b.extend(png.into_inner());
    for _ in 0..desenhos {
        b.extend([0x1b, 0x40, 0, 0]);
        b.extend([64i32, 52, 1, 2].iter().flat_map(|n| n.to_le_bytes()));
        b.extend([0.0f32, 1.1, 2.0, 0.9].iter().flat_map(|n| n.to_le_bytes()));
        b.extend(3i32.to_le_bytes());
        b.extend([0.0f32, 0.0, 100.0, 0.0, 0.0, 50.0].iter().flat_map(|n| n.to_le_bytes()));
    }
    let hex: String = b.iter().map(|b| format!("{b:02X}")).collect();
    let linhas: String = hex.as_bytes().chunks(254).map(|l| format!("310\n{}\n", std::str::from_utf8(l).unwrap())).collect();
    format!("0\nSECTION\n2\nENTITIES\n0\nOLE2FRAME\n8\n0\n10\n5\n20\n9\n11\n25\n21\n4\n{linhas}0\nENDSEC\n0\nEOF\n")
}

/// A figura colada vira imagem, só com o pedaço que aparece, e vai dentro do `.fcdz`; o DXF não a guarda, e avisa.
#[test]
fn figura_colada_vira_imagem_recortada() {
    let a = abrir(colado(1).as_bytes()).unwrap();
    assert_eq!(chaves(&a.avisos), ["aviso.convertidos"]);
    let g = a.doc.entidades()[0].geometria.clone();
    let Geometria::Imagem { origem, u, v, arquivo } = &g else { panic!("{g:?}") };
    assert_eq!((*origem, *u, *v), (Ponto::novo(5.0, 4.0), Ponto::novo(20.0, 0.0), Ponto::novo(0.0, 5.0)));
    let figura = image::load_from_memory(&feathercad_io::figura::bytes(arquivo).unwrap()).unwrap().to_rgba8();
    assert_eq!((figura.dimensions(), figura.get_pixel(1, 0).0), ((2, 1), [200, 1, 0, 255]));
    let volta = abrir(&feathercad_io::gravar(&a.doc, Formato::Fcdz).unwrap().bytes).unwrap();
    assert_eq!(volta.doc.entidades()[0].geometria, g);
    for f in [Formato::Dxf, Formato::DxfR12] {
        let s = feathercad_io::gravar(&a.doc, f).unwrap();
        assert!(s.avisos.iter().any(|m| m.chave == "aviso.imagemNaoGravada"), "{:?}", s.avisos);
        assert!(abrir(&s.bytes).unwrap().doc.entidades().is_empty());
    }
    // Dois desenhos no mesmo EMF: a figura não é o objeto inteiro.
    assert_eq!(chaves(&abrir(colado(2).as_bytes()).unwrap().avisos), ["aviso.objetoColadoIgnorado"]);
}

// ---------- objetos virados para baixo ou de lado (OCS) ----------

/// Bloco `B` (base 1,0): linha de (1,0) a (3,0), linha em pé de (1,0,0) a (1,0,5) e um círculo.
const BLOCO_B: &str = "0 SECTION|2 BLOCKS|0 BLOCK|2 B|10 1|20 0|0 LINE|8 0|10 1|20 0|11 3|21 0|0 LINE|8 0|10 1|20 0|30 0|11 1|21 0|31 5|\
0 CIRCLE|8 0|10 1|20 0|40 2|0 ENDBLK|0 BLOCK|2 FORA|10 0|20 0|0 INSERT|8 0|2 B|10 10|20 0|0 ENDBLK|0 ENDSEC";

fn caixa(g: &Geometria) -> [f64; 4] {
    let mut c = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    g.para_cada_ponto_de_caixa(&mut |p| c = [c[0].min(p.x), c[1].min(p.y), c[2].max(p.x), c[3].max(p.y)]);
    c.map(|v| (v * 1e3).round() / 1e3 + 0.0)
}

#[test]
fn o_que_esta_virado_para_baixo_aparece_espelhado_no_lugar() {
    let tags = "0 INSERT|8 0|2 B|10 -100|20 7|50 30|230 -1|0 LWPOLYLINE|8 0|90 2|10 -5|20 0|42 1|10 -8|20 0|230 -1|\
0 TEXT|8 0|10 -40|20 2|40 1|1 a|50 10|230 -1|0 ELLIPSE|8 0|10 0|20 0|11 2|21 0|40 0.5|41 0|42 1.5707963267948966|230 -1";
    let a = abrir(com_entidades(BLOCO_B, tags).as_bytes()).unwrap();
    assert_eq!(chaves(&a.avisos), ["aviso.convertidos"], "só a elipse");
    let g = geometrias(&a.doc);
    assert_eq!(g[0], Geometria::Insercao { bloco: 0, ponto: p(100.0, 7.0), escala_x: 1.0, escala_y: -1.0, rotacao: 150.0 });
    let Geometria::Polilinha { vertices, .. } = &g[1] else { panic!() };
    assert_eq!((vertices[0].p.x, vertices[1].p.x, vertices[0].bulge), (5.0, 8.0, -1.0));
    // Lido da direita para a esquerda em x negativo: aqui ele se apoia à direita e continua legível.
    assert!(matches!(&g[2], Geometria::Texto { ponto, rotacao, h: AlinhaH::Direita, .. } if ponto.x == 40.0 && (rotacao - 350.0).abs() < 1e-9), "{:?}", g[2]);
    assert_eq!(caixa(&g[3]), [0.0, -1.0, 2.0, 0.0], "o quarto de elipse desce em vez de subir");
}

#[test]
fn a_polilinha_3d_ja_vem_no_lugar_mesmo_com_extrusao() {
    let v = |x: i32| format!("|0 VERTEX|8 0|10 {x}|20 1|30 2|70 32");
    let tags = |tipo: i32| format!("0 POLYLINE|8 0|66 1|70 {tipo}|230 -1{}{}|0 SEQEND", v(3), v(5));
    let g = |tipo| caixa(&geometrias(&abrir(com_entidades("", &tags(tipo)).as_bytes()).unwrap().doc)[0]);
    assert_eq!((g(8), g(0)), ([3.0, 1.0, 5.0, 1.0], [-5.0, 1.0, -3.0, 1.0]));
}

#[test]
fn o_bloco_de_lado_aparece_visto_de_cima_no_lugar_certo() {
    // Extrusão -Y: o X do objeto é o X do desenho, o Y dele é a altura e o Z dele é -Y.
    let tags = "0 INSERT|8 0|2 B|10 100|20 50|30 -7|220 -1|230 0|0 INSERT|8 0|2 FORA|10 100|20 50|30 -7|220 -1|230 0|\
0 ARC|8 0|10 4|20 0|30 0|40 1|50 0|51 180|220 1|230 0|0 TEXT|8 0|10 0|20 0|40 1|1 a|220 1|230 0";
    let a = abrir(com_entidades(BLOCO_B, tags).as_bytes()).unwrap();
    let blocos = a.doc.blocos();
    assert_eq!(blocos.iter().map(|b| b.nome.as_str()).collect::<Vec<_>>(), ["B", "FORA", "B_VISTA1", "FORA_VISTA2"], "a vista de B serve às duas");
    let g = geometrias(&a.doc);
    assert_eq!(g[0], Geometria::Insercao { bloco: 2, ponto: Ponto::novo3d(100.0, 7.0, 50.0), escala_x: 1.0, escala_y: 1.0, rotacao: 0.0 });
    let b = &blocos[2].entidades;
    assert_eq!(caixa(&b[0].geometria), [0.0, 0.0, 2.0, 0.0], "a linha deitada continua ao longo de X, a partir da base");
    assert_eq!(caixa(&b[1].geometria), [0.0, -5.0, 0.0, 0.0], "a que estava em pé no bloco aparece em planta");
    assert_eq!(caixa(&b[2].geometria), [-2.0, 0.0, 2.0, 0.0], "o círculo de perfil é um traço");
    assert!(matches!(&blocos[3].entidades[0].geometria, Geometria::Insercao { bloco: 2, ponto, .. } if ponto.x == 10.0));
    // Extrusão +Y: o X do objeto aponta para -X.
    assert_eq!(caixa(&g[2]), [-5.0, 0.0, -3.0, 0.0]);
    assert_eq!(g.len(), 3, "o texto de perfil não aparece em planta");
    let volta = abrir(&gravar(&a.doc, Formato::Dxf).unwrap().bytes).unwrap();
    assert_eq!(volta.doc.blocos().len(), 4);
    assert_eq!(geometrias(&volta.doc).iter().map(caixa).collect::<Vec<_>>(), g.iter().map(caixa).collect::<Vec<_>>());
}

#[test]
fn bloco_de_lado_que_se_insere_em_si_mesmo_nao_trava() {
    let b = "0 SECTION|2 BLOCKS|0 BLOCK|2 B|10 0|20 0|0 INSERT|8 0|2 B|10 1|20 0|50 1|210 1|230 1|0 LINE|8 0|10 0|20 0|11 1|21 0|0 ENDBLK|0 ENDSEC";
    let a = abrir(com_entidades(b, "0 INSERT|8 0|2 B|10 0|20 0|220 1|230 0").as_bytes()).unwrap();
    assert!(a.doc.blocos().len() <= 5001);
}

/// O objeto colado volta ao DXF como era, no lugar novo; girado, ele não cabe no `OLE2FRAME`, e avisa.
#[test]
fn figura_colada_volta_ao_dxf_como_objeto() {
    // O cabeçalho do AutoCAD: a marca, os quatro cantos, o resto até 128 bytes e a assinatura do arquivo OLE.
    let cabeca = format!("310\n8055{}D0CF11E0\n310\n", "00".repeat(126));
    let a = abrir(colado(1).replacen("310\n", &cabeca, 1).as_bytes()).unwrap();
    let original = a.doc.entidades()[0].geometria.clone();
    let gravar_em = |t: &Transf| {
        let g = feathercad_core::edicao::transformar(&original, t);
        let nova = NovaEntidade { camada: 0, cor: None, geometria: g.clone(), props: Default::default(), espaco: Default::default() };
        (g, gravar(&Documento::de_partes(vec![Camada::nova("0", 0xFF_FF_FF)], 0, vec![nova]), Formato::Dxf).unwrap())
    };
    let (movida, s) = gravar_em(&Transf::mover(100.0, 0.0));
    assert!(s.avisos.is_empty(), "{:?}", s.avisos);
    let aparencia = |g: &Geometria| match g {
        Geometria::Imagem { origem, u, v, arquivo } => (*origem, *u, *v, feathercad_io::figura::pontos(arquivo).unwrap()),
        g => panic!("{g:?}"),
    };
    assert_eq!(aparencia(&geometrias(&abrir(&s.bytes).unwrap().doc)[0]), aparencia(&movida));
    // O primeiro canto do cabeçalho também muda: 105 e 9.
    let canto: String = [105.0f64, 9.0].iter().flat_map(|n| n.to_le_bytes()).map(|b| format!("{b:02X}")).collect();
    assert!(String::from_utf8(s.bytes).unwrap().contains(&format!("8055{canto}")));
    assert_eq!(chaves(&gravar_em(&Transf::girar(p(0.0, 0.0), 30.0)).1.avisos), ["aviso.imagemNaoGravada"]);
}
