//! Gravação de DXF R2004 (AC1018), o DXF padrão do app: a versão mais antiga que tem tudo o que o motor guarda
//! (o R2000 não tem cor verdadeira). O R12 fica em `escritor.rs`, para programas antigos.
//!
//! Cada objeto tem um *handle* único e o *handle* do dono; as entidades são do BLOCK_RECORD do espaço (ou do bloco)
//! em que estão. Conferido com `ezdxf.audit()` e com o ODA File Converter (`scripts/conferir_dxf.py`).

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek, SeekFrom};

use feathercad_core::documento::{Camada, Documento, Espaco, Geometria, InfoLayout, LinhaDePadrao, NovaEntidade, Propriedades, TipoLinha, Unidade};
use feathercad_core::folha::papel_mm;
use feathercad_core::geom::{Ponto, Vertice};
use feathercad_core::quadro::lacos_da_hachura;
use feathercad_core::sessao::Mensagem;

use super::escritor::{alinhamento, ponto3, ponto3d, tag, tracos_do_tipo_de_linha};
use super::{codificar_texto, codificar_u, CAMADA_DAS_JANELAS, FEATHERCAD};
use crate::aci::{aci_para_rgb, rgb_para_aci};

type Handle = u64;

const ZERO: Ponto = Ponto { x: 0.0, y: 0.0, z: 0.0 };

// Os objetos que todo arquivo tem, de handle fixo. As tabelas primeiro.
const T_LAYER: Handle = 0x1;
const T_LTYPE: Handle = 0x2;
const T_APPID: Handle = 0x3;
const T_DIMSTYLE: Handle = 0x4;
const T_STYLE: Handle = 0x5;
const T_UCS: Handle = 0x6;
const T_VIEW: Handle = 0x7;
const T_VPORT: Handle = 0x8;
const T_BLOCK_RECORD: Handle = 0x9;
const RAIZ: Handle = 0xA;
const D_GRUPOS: Handle = 0xB;
const D_LAYOUTS: Handle = 0xC;
const D_ESTILOS_DE_PLOTAGEM: Handle = 0xD;
const ESTILO_NORMAL: Handle = 0xE;
const D_IMAGENS: Handle = 0xF;
const VARIAVEIS_DE_IMAGEM: Handle = 0x10;
const LAYOUT_MODELO: Handle = 0x11;
const LAYOUT_PAPEL: Handle = 0x12;
/// Os BLOCK_RECORD do modelo e do papel; os dos blocos do desenho vêm em seguida, na ordem deles.
const MODELO: Handle = 0x13;
const PAPEL: Handle = 0x14;
const PRIMEIRO_BLOCO: Handle = 0x15;

/// As espessuras de linha que o DXF aceita, em centésimos de milímetro.
const ESPESSURAS: [i32; 24] = [0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211];

/// As classes que o AutoCAD pede declaradas: nome no DXF, classe, aplicativo, marcas de proxy e se é entidade.
const CLASSES: [(&str, &str, &str, i32, i32); 7] = [
    ("ACDBDICTIONARYWDFLT", "AcDbDictionaryWithDefault", "ObjectDBX Classes", 0, 0),
    ("ACDBPLACEHOLDER", "AcDbPlaceHolder", "ObjectDBX Classes", 0, 0),
    ("LAYOUT", "AcDbLayout", "ObjectDBX Classes", 0, 0),
    ("RASTERVARIABLES", "AcDbRasterVariables", "ISM", 0, 0),
    ("IMAGE", "AcDbRasterImage", "ISM", 2175, 1),
    ("IMAGEDEF", "AcDbRasterImageDef", "ISM", 0, 0),
    ("IMAGEDEF_REACTOR", "AcDbRasterImageDefReactor", "ISM", 1, 0),
];

/// As das máscaras, só declaradas quando há uma.
const CLASSES_DA_MASCARA: [(&str, &str, &str, i32, i32); 2] = [("WIPEOUT", "AcDbWipeout", "WipeOut", 127, 1), ("WIPEOUTVARIABLES", "AcDbWipeoutVariables", "WipeOut", 0, 0)];

/// Um arquivo de imagem usado no desenho (o `IMAGEDEF`) e os `IMAGEDEF_REACTOR` das inserções dele.
struct Imagem<'a> {
    arquivo: &'a str,
    handle: Handle,
    pixels: (u32, u32),
    /// (reator, a entidade IMAGE dele)
    reatores: Vec<(Handle, Handle)>,
}

/// Um layout do desenho no arquivo: o BLOCK_RECORD do espaço, o LAYOUT e a `VIEWPORT` que é a própria folha.
struct PapelGravado {
    bloco: Handle,
    layout: Handle,
    folha: Handle,
}

struct Grupo {
    handle: Handle,
    membros: Vec<Handle>,
}

/// O que se conta ao gravar, para virar avisos.
#[derive(Default)]
struct Contas {
    grupos_em_bloco: usize,
    espessuras_trocadas: usize,
    arcos_3d: usize,
    imagens_sem_arquivo: usize,
    imagens_embutidas: usize,
}

/// O que toda entidade tem além da forma.
struct Peca<'a> {
    camada: usize,
    cor: Option<u32>,
    props: &'a Propriedades,
    dono: Handle,
    papel: bool,
}

struct Escritor<'a> {
    doc: &'a Documento,
    s: String,
    proximo: Handle,
    /// Os nomes das camadas já codificados, na ordem delas.
    camadas: Vec<String>,
    /// Cor → índice ACI mais próximo (achar varre a tabela toda; um desenho usa poucas cores).
    cores: HashMap<u32, u16>,
    /// Por número e espaço: um GROUP não pode ter objetos do modelo e do papel.
    grupos: BTreeMap<(u32, Handle), Grupo>,
    /// Vazio: o papel é o de fábrica, e vai só o layout obrigatório. O primeiro é o papel ativo.
    papeis: Vec<PapelGravado>,
    imagens: Vec<Imagem<'a>>,
    com_mascara: bool,
    contas: Contas,
}

impl<'a> Escritor<'a> {
    fn novo(doc: &'a Documento) -> Self {
        let mut e = Self {
            doc,
            s: String::with_capacity(256 * doc.entidades().len() + 16 * 1024),
            proximo: PRIMEIRO_BLOCO + doc.blocos().len() as Handle,
            camadas: doc.camadas().iter().map(|c| codificar_u(&c.nome)).collect(),
            cores: HashMap::new(),
            grupos: BTreeMap::new(),
            papeis: Vec::new(),
            imagens: Vec::new(),
            com_mascara: doc.blocos_com_mascara().is_some(),
            contas: Contas::default(),
        };
        if !doc.papel_de_fabrica() {
            for i in 0..doc.layouts().len() {
                let (bloco, layout) = if i == 0 { (PAPEL, LAYOUT_PAPEL) } else { (e.handle(), e.handle()) };
                let folha = e.handle();
                e.papeis.push(PapelGravado { bloco, layout, folha });
            }
        }
        for n in doc.entidades() {
            if let Some(g) = n.props.grupo {
                let chave = (g, e.espaco(&n.espaco));
                if !e.grupos.contains_key(&chave) {
                    let handle = e.handle();
                    e.grupos.insert(chave, Grupo { handle, membros: Vec::new() });
                }
            }
        }
        e
    }

    /// O BLOCK_RECORD do espaço de uma entidade (um layout que não existe vale o papel ativo).
    fn espaco(&self, e: &Espaco) -> Handle {
        match e {
            Espaco::Modelo => MODELO,
            Espaco::Layout(nome) => self.doc.layouts().iter().position(|l| l.nome == *nome).and_then(|i| self.papeis.get(i)).map_or(PAPEL, |p| p.bloco),
        }
    }

    fn handle(&mut self) -> Handle {
        self.proximo += 1;
        self.proximo - 1
    }

    fn tag(&mut self, codigo: i32, valor: impl std::fmt::Display) {
        tag(&mut self.s, codigo, valor);
    }

    fn tags(&mut self, tags: &[(i32, &str)]) {
        for (c, v) in tags {
            self.tag(*c, v);
        }
    }

    fn ponteiro(&mut self, codigo: i32, h: Handle) {
        self.tag(codigo, format_args!("{h:X}"));
    }

    /// O começo de um objeto que não é desenho: tipo, handle e dono.
    fn objeto(&mut self, tipo: &str, handle: Handle, dono: Handle) {
        self.tag(0, tipo);
        self.ponteiro(if tipo == "DIMSTYLE" { 105 } else { 5 }, handle);
        self.ponteiro(330, dono);
    }

    fn reatores(&mut self, quem: &[Handle]) {
        self.tag(102, "{ACAD_REACTORS");
        for h in quem {
            self.ponteiro(330, *h);
        }
        self.tag(102, "}");
    }

    /// `62` (o ACI mais próximo) e, se ele não é a cor exata, `420` (a cor verdadeira).
    fn cor(&mut self, rgb: u32, sinal: i32) {
        let aci = *self.cores.entry(rgb).or_insert_with(|| rgb_para_aci(rgb));
        self.tag(62, sinal * i32::from(aci));
        if aci_para_rgb(aci) != rgb {
            self.tag(420, rgb);
        }
    }

    /// `370`: a espessura aceita pelo DXF mais próxima.
    fn espessura(&mut self, mm: f32) {
        let pedida = f64::from(mm) * 100.0;
        let e = ESPESSURAS.into_iter().min_by(|a, b| (f64::from(*a) - pedida).abs().total_cmp(&(f64::from(*b) - pedida).abs())).unwrap_or(0);
        if (f64::from(e) - pedida).abs() > 0.01 {
            self.contas.espessuras_trocadas += 1;
        }
        self.tag(370, e);
    }

    // ---------------------------------------------------------------- tabelas

    fn tabela(&mut self, nome: &str, handle: Handle, quantos: usize) {
        self.tag(0, "TABLE");
        self.tag(2, nome);
        self.ponteiro(5, handle);
        self.tags(&[(330, "0"), (100, "AcDbSymbolTable")]);
        self.tag(70, quantos);
        if nome == "DIMSTYLE" {
            self.tag(100, "AcDbDimStyleTable");
        }
    }

    /// Uma linha de tabela: handle, dono, a subclasse e o nome.
    fn registro(&mut self, tipo: &str, handle: Handle, dono: Handle, subclasse: &str, nome: &str) {
        self.objeto(tipo, handle, dono);
        self.tags(&[(100, "AcDbSymbolTableRecord"), (100, subclasse), (2, nome)]);
    }

    fn tabelas(&mut self) {
        self.tags(&[(0, "SECTION"), (2, "TABLES")]);
        self.vista_inicial();
        self.tipos_de_linha();
        self.tabela_de_camadas();
        self.tabela("STYLE", T_STYLE, 1);
        let h = self.handle();
        self.registro("STYLE", h, T_STYLE, "AcDbTextStyleTableRecord", "Standard");
        self.tags(&[(70, "0"), (40, "0"), (41, "1"), (50, "0"), (71, "0"), (42, "2.5"), (3, "txt"), (4, ""), (0, "ENDTAB")]);
        self.tabela("VIEW", T_VIEW, 0);
        self.tag(0, "ENDTAB");
        self.tabela("UCS", T_UCS, 0);
        self.tag(0, "ENDTAB");
        let nossos = if self.papeis.is_empty() { None } else { Some(FEATHERCAD) };
        self.tabela("APPID", T_APPID, 2 + usize::from(nossos.is_some()));
        for nome in ["ACAD", "AcCmTransparency"].into_iter().chain(nossos) {
            let h = self.handle();
            self.registro("APPID", h, T_APPID, "AcDbRegAppTableRecord", nome);
            self.tag(70, 0);
        }
        self.tag(0, "ENDTAB");
        self.tabela("DIMSTYLE", T_DIMSTYLE, 1);
        let h = self.handle();
        self.registro("DIMSTYLE", h, T_DIMSTYLE, "AcDbDimStyleTableRecord", "Standard");
        self.tags(&[(70, "0"), (0, "ENDTAB")]);
        let outros: Vec<(String, Handle, Handle)> = self.papeis.iter().enumerate().skip(1).map(|(i, p)| (nome_do_espaco(i), p.bloco, p.layout)).collect();
        self.tabela("BLOCK_RECORD", T_BLOCK_RECORD, 2 + outros.len() + self.doc.blocos().len());
        for (nome, h, layout) in [("*Model_Space", MODELO, LAYOUT_MODELO), ("*Paper_Space", PAPEL, LAYOUT_PAPEL)].into_iter().chain(outros.iter().map(|(n, b, l)| (n.as_str(), *b, *l))) {
            self.registro("BLOCK_RECORD", h, T_BLOCK_RECORD, "AcDbBlockTableRecord", nome);
            self.ponteiro(340, layout);
        }
        for (i, b) in self.doc.blocos().iter().enumerate() {
            self.registro("BLOCK_RECORD", PRIMEIRO_BLOCO + i as Handle, T_BLOCK_RECORD, "AcDbBlockTableRecord", &codificar_u(&b.nome));
            self.tag(340, 0);
        }
        self.tags(&[(0, "ENDTAB"), (0, "ENDSEC")]);
    }

    /// A tabela VPORT: o arquivo abre enquadrado no desenho.
    fn vista_inicial(&mut self) {
        let (min, max) = self.doc.caixa().unwrap_or((ZERO, ZERO));
        let (largura, altura) = (max.x - min.x, max.y - min.y);
        const PROPORCAO: f64 = 1.6;
        let visto = (altura.max(largura / PROPORCAO) * 1.05).max(1e-6);
        let visto = if largura.max(altura) > 0.0 { visto } else { 297.0 };
        self.tabela("VPORT", T_VPORT, 1);
        let h = self.handle();
        self.registro("VPORT", h, T_VPORT, "AcDbViewportTableRecord", "*Active");
        self.tags(&[(70, "0"), (10, "0"), (20, "0"), (11, "1"), (21, "1")]);
        self.tag(12, (min.x + max.x) / 2.0);
        self.tag(22, (min.y + max.y) / 2.0);
        self.tags(&[(13, "0"), (23, "0"), (14, "10"), (24, "10"), (15, "10"), (25, "10"), (16, "0"), (26, "0"), (36, "1"), (17, "0"), (27, "0"), (37, "0")]);
        self.tag(40, visto);
        self.tag(41, PROPORCAO);
        self.tags(&[(42, "50"), (43, "0"), (44, "0"), (50, "0"), (51, "0"), (71, "0"), (72, "1000"), (73, "1"), (74, "3"), (75, "0"), (76, "0"), (77, "0"), (78, "0"), (0, "ENDTAB")]);
    }

    fn tipos_de_linha(&mut self) {
        self.tabela("LTYPE", T_LTYPE, 2 + TipoLinha::TODOS.len());
        let nomes = [("ByBlock", &[] as &[f64]), ("ByLayer", &[])];
        for (nome, tracos) in nomes.into_iter().chain(TipoLinha::TODOS.into_iter().map(|t| (t.nome_dxf(), tracos_do_tipo_de_linha(t)))) {
            let h = self.handle();
            self.registro("LTYPE", h, T_LTYPE, "AcDbLinetypeTableRecord", nome);
            self.tag(70, 0);
            self.tag(3, if tracos.is_empty() { "" } else { nome });
            self.tag(72, 65);
            self.tag(73, tracos.len());
            self.tag(40, tracos.iter().fold(0.0, |soma, t| soma + t.abs()));
            for t in tracos {
                self.tag(49, t);
                self.tag(74, 0);
            }
        }
        self.tag(0, "ENDTAB");
    }

    fn tabela_de_camadas(&mut self) {
        // O DXF exige a camada `0`.
        let zero = (!self.doc.camadas().iter().any(|c| c.nome == "0")).then(|| Camada::nova("0", 0xFF_FF_FF));
        let das_janelas = !self.papeis.is_empty();
        self.tabela("LAYER", T_LAYER, self.doc.camadas().len() + usize::from(zero.is_some()) + usize::from(das_janelas));
        for c in self.doc.camadas().iter().chain(&zero) {
            let h = self.handle();
            self.registro("LAYER", h, T_LAYER, "AcDbLayerTableRecord", &codificar_u(&c.nome));
            self.tag(70, i32::from(c.congelada) + 4 * i32::from(c.bloqueada));
            // Cor negativa = camada desligada.
            self.cor(c.cor, if c.ligada { 1 } else { -1 });
            self.tag(6, c.tipo_linha.nome_dxf());
            if !c.plotar {
                self.tag(290, 0);
            }
            match c.espessura {
                Some(mm) => self.espessura(mm),
                None => self.tag(370, -3),
            }
            self.ponteiro(390, ESTILO_NORMAL);
            if c.transparencia > 0 {
                let alfa = (f64::from(100 - c.transparencia.min(100)) * 2.55).round() as u32;
                self.tag(1001, "AcCmTransparency");
                self.tag(1071, 0x0200_0000 | alfa);
            }
        }
        if das_janelas {
            // Sem plotar, como aqui: a moldura da janela é só da tela. O leitor daqui reconhece a marca e não a traz.
            let h = self.handle();
            self.registro("LAYER", h, T_LAYER, "AcDbLayerTableRecord", CAMADA_DAS_JANELAS);
            self.tags(&[(70, "0"), (62, "8"), (6, "Continuous"), (290, "0"), (370, "-3")]);
            self.ponteiro(390, ESTILO_NORMAL);
            self.tags(&[(1001, FEATHERCAD), (1070, "1")]);
        }
        self.tag(0, "ENDTAB");
    }

    // ---------------------------------------------------------------- blocos e entidades

    fn blocos(&mut self) {
        self.tags(&[(0, "SECTION"), (2, "BLOCKS")]);
        // O conteúdo do modelo e do papel ativo vai em ENTITIES: aqui os dois ficam vazios.
        self.bloco("*Model_Space", MODELO, ZERO, &[]);
        self.bloco("*Paper_Space", PAPEL, ZERO, &[]);
        for i in 1..self.papeis.len() {
            let dono = self.papeis[i].bloco;
            self.abrir_bloco(&nome_do_espaco(i), dono, ZERO);
            self.janelas(i);
            self.entidades_do_espaco(|e| e == dono);
            self.fechar_bloco(dono);
        }
        let doc = self.doc;
        for (i, b) in doc.blocos().iter().enumerate() {
            self.bloco(&codificar_u(&b.nome), PRIMEIRO_BLOCO + i as Handle, b.base, &b.entidades);
        }
        self.tag(0, "ENDSEC");
    }

    fn bloco(&mut self, nome: &str, dono: Handle, base: Ponto, dentro: &'a [NovaEntidade]) {
        self.abrir_bloco(nome, dono, base);
        for n in dentro {
            self.contas.grupos_em_bloco += usize::from(n.props.grupo.is_some());
            self.entidade(&Peca { camada: n.camada, cor: n.cor, props: &n.props, dono, papel: false }, &n.geometria, None);
        }
        self.fechar_bloco(dono);
    }

    fn abrir_bloco(&mut self, nome: &str, dono: Handle, base: Ponto) {
        let h = self.handle();
        self.objeto("BLOCK", h, dono);
        self.tags(&[(100, "AcDbEntity"), (8, "0"), (100, "AcDbBlockBegin"), (2, nome)]);
        // 1 = anônimo (`*D1`, `*U2`…).
        self.tag(70, i32::from(nome.starts_with('*') && dono != MODELO && dono != PAPEL && self.papeis.iter().all(|p| p.bloco != dono)));
        ponto3d(&mut self.s, 10, base);
        self.tags(&[(3, nome), (1, "")]);
    }

    fn fechar_bloco(&mut self, dono: Handle) {
        let h = self.handle();
        self.objeto("ENDBLK", h, dono);
        self.tags(&[(100, "AcDbEntity"), (8, "0"), (100, "AcDbBlockEnd")]);
    }

    fn entidades(&mut self) {
        self.tags(&[(0, "SECTION"), (2, "ENTITIES")]);
        self.janelas(0);
        self.entidades_do_espaco(|e| e == MODELO || e == PAPEL);
        self.tag(0, "ENDSEC");
    }

    fn entidades_do_espaco(&mut self, entra: impl Fn(Handle) -> bool) {
        let doc = self.doc;
        for e in doc.entidades() {
            let dono = self.espaco(&e.espaco);
            if entra(dono) {
                self.entidade(&Peca { camada: e.camada, cor: e.cor, props: &e.props, dono, papel: dono != MODELO }, &e.geometria, e.props.grupo.map(|g| (g, dono)));
            }
        }
    }

    /// As `VIEWPORT` do layout `i`: a de número 1, que é a própria folha (sem ela o AutoCAD toma a primeira janela como
    /// folha), e as janelas dele.
    fn janelas(&mut self, i: usize) {
        let doc = self.doc;
        let (Some(l), Some(&PapelGravado { bloco, folha, .. })) = (doc.layouts().get(i), self.papeis.get(i)) else { return };
        let meio = Ponto::novo(l.largura_mm / 2.0, l.altura_mm / 2.0);
        self.janela(folha, bloco, 1, (meio, l.largura_mm * 1.1, l.altura_mm * 1.1), (meio, l.altura_mm * 1.1), false);
        for (n, v) in l.viewports.iter().enumerate() {
            let (centro, denominador) = doc.enquadramento(v);
            let mm = doc.unidade().unwrap_or(Unidade::Milimetro).em_milimetros();
            let h = self.handle();
            self.janela(h, bloco, n + 2, (v.centro_papel, v.largura_papel, v.altura_papel), (centro, v.altura_papel * denominador / mm), v.bloqueada);
            if v.automatica() {
                // O DXF só tem escala fixa: a marca diz ao leitor daqui que esta segue o desenho.
                self.tags(&[(1001, FEATHERCAD), (1070, "1")]);
            }
        }
    }

    fn janela(&mut self, handle: Handle, dono: Handle, numero: usize, (centro, largura, altura): (Ponto, f64, f64), (visto, altura_vista): (Ponto, f64), travada: bool) {
        self.objeto("VIEWPORT", handle, dono);
        self.tags(&[(100, "AcDbEntity"), (67, "1"), (8, CAMADA_DAS_JANELAS), (100, "AcDbViewport")]);
        ponto3d(&mut self.s, 10, Ponto::novo(centro.x, centro.y));
        self.tag(40, largura);
        self.tag(41, altura);
        self.tag(68, numero);
        self.tag(69, numero);
        self.tag(12, visto.x);
        self.tag(22, visto.y);
        self.tags(&[(13, "0"), (23, "0"), (14, "10"), (24, "10"), (15, "10"), (25, "10"), (16, "0"), (26, "0"), (36, "1"), (17, "0"), (27, "0"), (37, "0"), (42, "50"), (43, "0"), (44, "0")]);
        self.tag(45, altura_vista);
        self.tags(&[(50, "0"), (51, "0"), (72, "1000")]);
        // 0x8060: ligada, com o ícone do UCS; 0x4000: escala travada.
        self.tag(90, 0x8060 + if travada { 0x4000 } else { 0 });
        self.tags(&[(1, ""), (281, "0"), (71, "1"), (74, "0"), (110, "0"), (120, "0"), (130, "0"), (111, "1"), (121, "0"), (131, "0"), (112, "0"), (122, "1"), (132, "0"), (79, "0"), (146, "0")]);
    }

    /// O começo comum de toda entidade. Devolve o handle dela.
    fn cabeca(&mut self, p: &Peca, tipo: &str, grupo: Option<(u32, Handle)>) -> Handle {
        let h = self.handle();
        self.tag(0, tipo);
        self.ponteiro(5, h);
        if let Some(g) = grupo.and_then(|g| self.grupos.get_mut(&g)) {
            g.membros.push(h);
            let dono = g.handle;
            self.reatores(&[dono]);
        }
        self.ponteiro(330, p.dono);
        self.tag(100, "AcDbEntity");
        if p.papel {
            self.tag(67, 1);
        }
        tag(&mut self.s, 8, self.camadas.get(p.camada).map_or("0", String::as_str));
        if let Some(t) = p.props.tipo_linha {
            self.tag(6, t.nome_dxf());
        }
        if let Some(cor) = p.cor {
            self.cor(cor, 1);
        }
        if let Some(mm) = p.props.espessura {
            self.espessura(mm);
        }
        h
    }

    fn entidade(&mut self, p: &Peca, g: &'a Geometria, grupo: Option<(u32, Handle)>) {
        match g {
            Geometria::Linha { a, b } => {
                self.cabeca(p, "LINE", grupo);
                self.tag(100, "AcDbLine");
                ponto3d(&mut self.s, 10, *a);
                ponto3d(&mut self.s, 11, *b);
            }
            Geometria::Face3D { p1, p2, p3, p4 } => {
                self.cabeca(p, "3DFACE", grupo);
                self.tag(100, "AcDbFace");
                for (i, canto) in [p1, p2, p3, p4].into_iter().enumerate() {
                    ponto3d(&mut self.s, 10 + i as i32, *canto);
                }
            }
            Geometria::Polilinha { vertices, fechada } => self.polilinha(p, vertices, *fechada, grupo),
            Geometria::Circulo { centro, raio } => {
                self.cabeca(p, "CIRCLE", grupo);
                self.tag(100, "AcDbCircle");
                ponto3d(&mut self.s, 10, *centro);
                self.tag(40, raio);
            }
            Geometria::Arco { centro, raio, inicio, fim } => {
                self.cabeca(p, "ARC", grupo);
                self.tag(100, "AcDbCircle");
                ponto3d(&mut self.s, 10, *centro);
                self.tag(40, raio);
                self.tag(100, "AcDbArc");
                self.tag(50, inicio);
                self.tag(51, fim);
            }
            Geometria::Texto { ponto, altura, rotacao, conteudo, h, v } => {
                self.cabeca(p, "TEXT", grupo);
                self.tag(100, "AcDbText");
                ponto3d(&mut self.s, 10, *ponto);
                self.tag(40, altura);
                self.tag(1, codificar_texto(conteudo));
                if *rotacao != 0.0 {
                    self.tag(50, rotacao);
                }
                if let Some(l) = p.props.largura_texto {
                    self.tag(41, l);
                }
                let (ch, cv) = alinhamento(*h, *v);
                self.tag(72, ch);
                if ch != 0 || cv != 0 {
                    // Com alinhamento, o ponto que vale é o 11: repete o de inserção.
                    ponto3d(&mut self.s, 11, *ponto);
                }
                self.tag(100, "AcDbText");
                self.tag(73, cv);
            }
            Geometria::Ponto { p: onde } => {
                self.cabeca(p, "POINT", grupo);
                self.tag(100, "AcDbPoint");
                ponto3d(&mut self.s, 10, *onde);
            }
            Geometria::Hachura { contornos, .. } if g.eh_mascara() => self.mascara(p, contornos, grupo),
            Geometria::Hachura { contornos, padrao, nome } => self.hachura(p, contornos, padrao, nome, grupo),
            Geometria::Imagem { origem, u, v, arquivo } => self.imagem(p, [*origem, *u, *v], arquivo, grupo),
            Geometria::Insercao { bloco, ponto, escala_x, escala_y, rotacao } => {
                // Bloco que não existe (índice solto) não gera INSERT: o arquivo ficaria inválido.
                let Some(b) = self.doc.blocos().get(*bloco) else { return };
                self.cabeca(p, "INSERT", grupo);
                self.tag(100, "AcDbBlockReference");
                self.tag(2, codificar_u(&b.nome));
                ponto3d(&mut self.s, 10, *ponto);
                self.tag(41, escala_x);
                self.tag(42, escala_y);
                // Escala igual em X e Y vale também em Z: só assim outros programas a tratam como uniforme.
                self.tag(43, if escala_x.abs() == escala_y.abs() { escala_x.abs() } else { 1.0 });
                self.tag(50, rotacao);
            }
        }
    }

    /// Plana (todo Z igual) é `LWPOLYLINE`, com o Z na elevação; senão, `POLYLINE` 3D.
    fn polilinha(&mut self, p: &Peca, vertices: &[Vertice], fechada: bool, grupo: Option<(u32, Handle)>) {
        let z = vertices.first().map_or(0.0, |v| v.p.z);
        if vertices.iter().all(|v| v.p.z == z) {
            self.cabeca(p, "LWPOLYLINE", grupo);
            self.tag(100, "AcDbPolyline");
            self.tag(90, vertices.len());
            self.tag(70, i32::from(fechada));
            if z != 0.0 {
                self.tag(38, z);
            }
            self.vertices_planos(vertices, false);
            return;
        }
        self.contas.arcos_3d += usize::from(vertices.iter().any(|v| v.bulge != 0.0));
        let dona = self.cabeca(p, "POLYLINE", grupo);
        self.tags(&[(100, "AcDb3dPolyline"), (66, "1")]);
        ponto3(&mut self.s, 10, 0.0, 0.0);
        self.tag(70, 8 + i32::from(fechada));
        let filha = Peca { dono: dona, ..*p };
        for v in vertices {
            self.cabeca(&filha, "VERTEX", None);
            self.tags(&[(100, "AcDbVertex"), (100, "AcDb3dPolylineVertex")]);
            ponto3d(&mut self.s, 10, v.p);
            self.tag(70, 32);
            // Os outros programas ignoram a curva de um vértice 3D (por isso o aviso), mas o FeatherCAD a lê de volta.
            if v.bulge != 0.0 {
                self.tag(42, v.bulge);
            }
        }
        self.cabeca(&filha, "SEQEND", None);
    }

    fn vertices_planos(&mut self, vertices: &[Vertice], sempre_bulge: bool) {
        for v in vertices {
            self.tag(10, v.p.x);
            self.tag(20, v.p.y);
            if sempre_bulge || v.bulge != 0.0 {
                self.tag(42, v.bulge);
            }
        }
    }

    fn hachura(&mut self, p: &Peca, contornos: &[Vec<Vertice>], padrao: &[LinhaDePadrao], nome: &str, grupo: Option<(u32, Handle)>) {
        // Sem nome = veio de um `SOLID` (o leitor o lê como hachura cheia): volta a ser um.
        if let ([laco], true) = (contornos, padrao.is_empty() && nome.is_empty()) {
            if matches!(laco.len(), 3 | 4) && laco.iter().all(|v| v.bulge == 0.0) {
                self.cabeca(p, "SOLID", grupo);
                self.tag(100, "AcDbTrace");
                for (i, k) in [0, 1, laco.len() - 1, 2].into_iter().enumerate() {
                    ponto3d(&mut self.s, 10 + i as i32, laco[k].p);
                }
                return;
            }
        }
        let lacos: Vec<&Vec<Vertice>> = contornos.iter().filter(|l| l.len() >= 2).collect();
        let Some(primeiro) = lacos.first().and_then(|l| l.first()) else { return };
        self.cabeca(p, "HATCH", grupo);
        self.tag(100, "AcDbHatch");
        ponto3d(&mut self.s, 10, Ponto::novo3d(0.0, 0.0, primeiro.p.z));
        self.tags(&[(210, "0"), (220, "0"), (230, "1")]);
        self.tag(2, if padrao.is_empty() { "SOLID".into() } else if nome.is_empty() { "_USER".into() } else { codificar_u(nome) });
        self.tag(70, i32::from(padrao.is_empty()));
        self.tag(71, 0);
        self.tag(91, lacos.len());
        for (i, laco) in lacos.into_iter().enumerate() {
            // 2 = contorno em polilinha, 1 = externo, 16 = os demais; quem vaza quem sai do estilo 0 (par-ímpar).
            self.tag(92, if i == 0 { 3 } else { 18 });
            let curvo = laco.iter().any(|v| v.bulge != 0.0);
            self.tag(72, i32::from(curvo));
            self.tag(73, 1);
            self.tag(93, laco.len());
            self.vertices_planos(laco, curvo);
            self.tag(97, 0);
        }
        self.tags(&[(75, "0"), (76, "1")]);
        if !padrao.is_empty() {
            self.tags(&[(52, "0"), (41, "1"), (77, "0")]);
            self.tag(78, padrao.len());
            for l in padrao {
                self.tag(53, l.angulo);
                self.tag(43, l.base.x);
                self.tag(44, l.base.y);
                self.tag(45, l.dx);
                self.tag(46, l.dy);
                self.tag(79, l.tracos.len());
                for t in &l.tracos {
                    self.tag(49, t);
                }
            }
        }
        self.tag(98, 0);
    }

    /// Um `WIPEOUT`: uma imagem de um pixel do tamanho da caixa do contorno, recortada por ele (Y para baixo, a partir do centro
    /// do pixel).
    fn mascara(&mut self, p: &Peca, contornos: &[Vec<Vertice>], grupo: Option<(u32, Handle)>) {
        let caixa = |pts: &mut dyn Iterator<Item = Ponto>| pts.fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |c, q| (c.0.min(q.x), c.1.min(q.y), c.2.max(q.x), c.3.max(q.y)));
        let (x0, y0, x1, y1) = caixa(&mut contornos.iter().flatten().map(|v| v.p));
        let lacos = lacos_da_hachura(contornos, ((x1 - x0).max(y1 - y0) / 2000.0).max(1e-9));
        let Some(laco) = lacos.first() else { return };
        // De novo: o arco de um bulge passa da caixa dos vértices.
        let (x0, y0, x1, y1) = caixa(&mut laco.iter().copied());
        let (w, h) = (x1 - x0, y1 - y0);
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.cabeca(p, "WIPEOUT", grupo);
        self.tags(&[(100, "AcDbWipeout"), (90, "0")]);
        ponto3d(&mut self.s, 10, Ponto::novo3d(x0, y0, laco[0].z));
        ponto3d(&mut self.s, 11, Ponto::novo(w, 0.0));
        ponto3d(&mut self.s, 12, Ponto::novo(0.0, h));
        self.tags(&[(13, "1"), (23, "1"), (340, "0"), (70, "7"), (280, "1"), (281, "50"), (282, "50"), (283, "0"), (360, "0"), (71, "2")]);
        // O AutoCAD exige o contorno fechado: o primeiro vértice de novo no fim.
        self.tag(91, laco.len() + 1);
        for q in laco.iter().chain(laco.first()) {
            self.tag(14, (q.x - x0) / w - 0.5);
            self.tag(24, 0.5 - (q.y - y0) / h);
        }
    }

    /// Um `OLE2FRAME`. `None` = a figura não traz o objeto de origem, ou foi girada ou espelhada (ele só fica reto).
    fn colado(&mut self, p: &Peca, [origem, u, v]: [Ponto; 3], arquivo: &str, grupo: Option<(u32, Handle)>) -> Option<()> {
        let torto = 1e-9 * (u.x.abs() + v.y.abs());
        if u.x <= 0.0 || v.y <= 0.0 || [u.y, u.z, v.x, v.z].iter().any(|d| d.abs() > torto) {
            return None;
        }
        let (cima, baixo) = (Ponto { y: origem.y + v.y, ..origem }, Ponto { x: origem.x + u.x, ..origem });
        let dados = super::colado::no_lugar(crate::figura::origem(arquivo)?, cima, baixo)?;
        self.cabeca(p, "OLE2FRAME", grupo);
        self.tags(&[(100, "AcDbOle2Frame"), (70, "2")]);
        ponto3d(&mut self.s, 10, cima);
        ponto3d(&mut self.s, 11, baixo);
        self.tags(&[(72, "1"), (73, "1")]);
        self.tag(90, dados.len());
        for pedaco in dados.chunks(127) {
            self.tag(310, pedaco.iter().map(|b| format!("{b:02X}")).collect::<String>());
        }
        self.tag(1, "OLE");
        Some(())
    }

    fn imagem(&mut self, p: &Peca, [origem, u, v]: [Ponto; 3], arquivo: &'a str, grupo: Option<(u32, Handle)>) {
        // A IMAGE do DXF só aponta para um arquivo: a figura colada volta como o objeto que era.
        if crate::figura::embutida(arquivo) {
            if self.colado(p, [origem, u, v], arquivo, grupo).is_none() {
                self.contas.imagens_embutidas += 1;
            }
            return;
        }
        let i = self.imagens.iter().position(|i| i.arquivo == arquivo).unwrap_or_else(|| {
            let pixels = tamanho_em_pixels(arquivo).unwrap_or_else(|| {
                self.contas.imagens_sem_arquivo += 1;
                // Sem o arquivo à mão: 1000 pontos de largura, na proporção do desenho.
                let modulo = |p: Ponto| p.x.hypot(p.y).max(1e-9);
                (1000, (1000.0 * modulo(v) / modulo(u)).round().clamp(1.0, 1e6) as u32)
            });
            let handle = self.handle();
            self.imagens.push(Imagem { arquivo, handle, pixels, reatores: Vec::new() });
            self.imagens.len() - 1
        });
        let (definicao, (largura, altura)) = (self.imagens[i].handle, self.imagens[i].pixels);
        let (largura, altura) = (f64::from(largura), f64::from(altura));
        let h = self.cabeca(p, "IMAGE", grupo);
        let reator = self.handle();
        self.imagens[i].reatores.push((reator, h));
        self.tags(&[(100, "AcDbRasterImage"), (90, "0")]);
        ponto3d(&mut self.s, 10, origem);
        // Os vetores são de um pixel.
        ponto3d(&mut self.s, 11, Ponto::novo3d(u.x / largura, u.y / largura, u.z / largura));
        ponto3d(&mut self.s, 12, Ponto::novo3d(v.x / altura, v.y / altura, v.z / altura));
        self.tag(13, largura);
        self.tag(23, altura);
        self.ponteiro(340, definicao);
        self.tags(&[(70, "3"), (280, "0"), (281, "50"), (282, "50"), (283, "0")]);
        self.ponteiro(360, reator);
        self.tags(&[(71, "1"), (91, "2"), (14, "-0.5"), (24, "-0.5")]);
        self.tag(14, largura - 0.5);
        self.tag(24, altura - 0.5);
    }

    // ---------------------------------------------------------------- objetos

    fn dicionario(&mut self, handle: Handle, dono: Handle, itens: &[(&str, Handle)]) {
        self.objeto("DICTIONARY", handle, dono);
        self.tags(&[(100, "AcDbDictionary"), (281, "1")]);
        for (nome, h) in itens {
            self.tag(3, nome);
            self.ponteiro(350, *h);
        }
    }

    fn objetos(&mut self) {
        self.tags(&[(0, "SECTION"), (2, "OBJECTS")]);
        let mut raiz = vec![("ACAD_GROUP", D_GRUPOS), ("ACAD_LAYOUT", D_LAYOUTS), ("ACAD_PLOTSTYLENAME", D_ESTILOS_DE_PLOTAGEM)];
        if !self.imagens.is_empty() {
            raiz.extend([("ACAD_IMAGE_DICT", D_IMAGENS), ("ACAD_IMAGE_VARS", VARIAVEIS_DE_IMAGEM)]);
        }
        let moldura = self.com_mascara.then(|| self.handle());
        raiz.extend(moldura.map(|h| ("ACAD_WIPEOUT_VARS", h)));
        self.dicionario(RAIZ, 0, &raiz);
        if let Some(h) = moldura {
            // 0 = as máscaras não mostram a moldura, como aqui.
            self.objeto("WIPEOUTVARIABLES", h, RAIZ);
            self.tags(&[(100, "AcDbWipeoutVariables"), (70, "0")]);
        }
        self.objetos_dos_grupos();
        self.layouts();
        self.objeto("ACDBDICTIONARYWDFLT", D_ESTILOS_DE_PLOTAGEM, RAIZ);
        self.tags(&[(100, "AcDbDictionary"), (281, "1"), (3, "Normal")]);
        self.ponteiro(350, ESTILO_NORMAL);
        self.tag(100, "AcDbDictionaryWithDefault");
        self.ponteiro(340, ESTILO_NORMAL);
        self.objeto("ACDBPLACEHOLDER", ESTILO_NORMAL, D_ESTILOS_DE_PLOTAGEM);
        if !self.imagens.is_empty() {
            self.objetos_das_imagens();
        }
        self.tags(&[(0, "ENDSEC"), (0, "EOF")]);
    }

    fn objetos_dos_grupos(&mut self) {
        let grupos = std::mem::take(&mut self.grupos);
        let nomes: Vec<(String, Handle)> = grupos.values().enumerate().map(|(i, g)| (format!("*A{}", i + 1), g.handle)).collect();
        self.dicionario(D_GRUPOS, RAIZ, &nomes.iter().map(|(n, h)| (n.as_str(), *h)).collect::<Vec<_>>());
        for g in grupos.values() {
            self.tag(0, "GROUP");
            self.ponteiro(5, g.handle);
            self.reatores(&[D_GRUPOS]);
            self.ponteiro(330, D_GRUPOS);
            // 70 = sem nome; 71 = um clique escolhe o grupo todo.
            self.tags(&[(100, "AcDbGroup"), (300, ""), (70, "1"), (71, "1")]);
            for m in &g.membros {
                self.ponteiro(340, *m);
            }
        }
    }

    /// `Model` e um LAYOUT por layout do desenho. Com o papel de fábrica, só o obrigatório, sem janelas.
    fn layouts(&mut self) {
        let fabrica = Documento::default();
        let doc = self.doc;
        let infos = if self.papeis.is_empty() { &fabrica.layouts()[..1] } else { doc.layouts() };
        let handles: Vec<(Handle, Handle, Option<Handle>)> = if self.papeis.is_empty() { vec![(LAYOUT_PAPEL, PAPEL, None)] } else { self.papeis.iter().map(|p| (p.layout, p.bloco, Some(p.folha))).collect() };
        let nomes: Vec<String> = infos.iter().map(|l| codificar_u(&l.nome)).collect();
        let itens: Vec<(&str, Handle)> = std::iter::once(("Model", LAYOUT_MODELO)).chain(nomes.iter().map(String::as_str).zip(handles.iter().map(|h| h.0))).collect();
        self.dicionario(D_LAYOUTS, RAIZ, &itens);
        self.layout("Model", 0, LAYOUT_MODELO, MODELO, &infos[0]);
        for (i, (l, (handle, bloco, folha))) in infos.iter().zip(&handles).enumerate() {
            self.layout(&nomes[i], i + 1, *handle, *bloco, l);
            if let Some(f) = folha {
                self.ponteiro(331, *f);
            }
        }
    }

    /// Um LAYOUT: as opções de impressão (sem impressora) e o espaço (`bloco`, um BLOCK_RECORD) que ele mostra.
    fn layout(&mut self, nome: &str, ordem: usize, handle: Handle, bloco: Handle, info: &InfoLayout) {
        let (largura, altura) = (info.largura_mm, info.altura_mm);
        let padrao = if papel_mm(&info.papel).is_some() { "ISO_" } else { "" };
        self.objeto("LAYOUT", handle, D_LAYOUTS);
        self.tags(&[(100, "AcDbPlotSettings"), (1, ""), (2, "none_device")]);
        self.tag(4, format_args!("{padrao}{}_({largura:.2}_x_{altura:.2}_MM)", codificar_u(&info.papel)));
        self.tags(&[(6, ""), (40, "0"), (41, "0"), (42, "0"), (43, "0")]);
        self.tag(44, largura);
        self.tag(45, altura);
        self.tags(&[(46, "0"), (47, "0"), (48, "0"), (49, "0"), (140, "0"), (141, "0"), (142, "1"), (143, "1")]);
        // 1024 = é o do modelo.
        self.tag(70, if ordem == 0 { 1024 } else { 0 });
        self.tags(&[(72, "1"), (73, "0"), (74, "5"), (7, ""), (75, "16"), (147, "1"), (148, "0"), (149, "0"), (100, "AcDbLayout")]);
        self.tag(1, nome);
        self.tag(70, 1);
        self.tag(71, ordem);
        self.tags(&[(10, "0"), (20, "0")]);
        self.tag(11, largura);
        self.tag(21, altura);
        self.tags(&[(12, "0"), (22, "0"), (32, "0"), (14, "1e20"), (24, "1e20"), (34, "1e20"), (15, "-1e20"), (25, "-1e20"), (35, "-1e20"), (146, "0")]);
        self.tags(&[(13, "0"), (23, "0"), (33, "0"), (16, "1"), (26, "0"), (36, "0"), (17, "0"), (27, "1"), (37, "0"), (76, "0")]);
        self.ponteiro(330, bloco);
    }

    fn objetos_das_imagens(&mut self) {
        let imagens = std::mem::take(&mut self.imagens);
        let nomes: Vec<(String, Handle)> = imagens.iter().enumerate().map(|(i, d)| (format!("imagem_{}", i + 1), d.handle)).collect();
        self.dicionario(D_IMAGENS, RAIZ, &nomes.iter().map(|(n, h)| (n.as_str(), *h)).collect::<Vec<_>>());
        self.objeto("RASTERVARIABLES", VARIAVEIS_DE_IMAGEM, RAIZ);
        self.tags(&[(100, "AcDbRasterVariables"), (90, "0"), (70, "0"), (71, "1"), (72, "0")]);
        for d in &imagens {
            self.tag(0, "IMAGEDEF");
            self.ponteiro(5, d.handle);
            self.reatores(&std::iter::once(D_IMAGENS).chain(d.reatores.iter().map(|r| r.0)).collect::<Vec<_>>());
            self.ponteiro(330, D_IMAGENS);
            self.tags(&[(100, "AcDbRasterImageDef"), (90, "0")]);
            self.tag(1, codificar_u(d.arquivo));
            self.tag(10, d.pixels.0);
            self.tag(20, d.pixels.1);
            self.tags(&[(11, "1"), (21, "1"), (280, "1"), (281, "0")]);
            for (reator, imagem) in &d.reatores {
                self.objeto("IMAGEDEF_REACTOR", *reator, *imagem);
                self.tags(&[(100, "AcDbRasterImageDefReactor"), (90, "2")]);
                self.ponteiro(330, *imagem);
            }
        }
    }

    /// HEADER e CLASSES: ficam por último porque o `$HANDSEED` tem de passar do maior handle usado.
    fn inicio(&self) -> String {
        let mut s = String::new();
        let mut poe = |tags: &[(i32, &str)]| tags.iter().for_each(|(c, v)| tag(&mut s, *c, v));
        poe(&[(0, "SECTION"), (2, "HEADER"), (9, "$ACADVER"), (1, "AC1018"), (9, "$DWGCODEPAGE"), (3, "ANSI_1252")]);
        poe(&[(9, "$HANDSEED"), (5, &format!("{:X}", self.proximo)), (9, "$MEASUREMENT"), (70, "1"), (9, "$TILEMODE"), (70, "1")]);
        poe(&[(9, "$PSTYLEMODE"), (290, "1"), (9, "$CLAYER"), (8, self.camadas.get(self.doc.camada_atual()).map_or("0", String::as_str))]);
        if let Some(u) = self.doc.unidade() {
            poe(&[(9, "$INSUNITS"), (70, &u.codigo_dxf().to_string())]);
        }
        if let Some((min, max)) = self.doc.caixa() {
            for (nome, p) in [("$EXTMIN", min), ("$EXTMAX", max)] {
                tag(&mut s, 9, nome);
                ponto3d(&mut s, 10, p);
            }
        }
        for (c, v) in [(0, "ENDSEC"), (0, "SECTION"), (2, "CLASSES")] {
            tag(&mut s, c, v);
        }
        for (nome, classe, aplicativo, proxy, entidade) in CLASSES.into_iter().chain(CLASSES_DA_MASCARA.into_iter().filter(|_| self.com_mascara)) {
            for (c, v) in [(0, "CLASS"), (1, nome), (2, classe), (3, aplicativo)] {
                tag(&mut s, c, v);
            }
            for (c, v) in [(90, proxy), (91, 0), (280, 0), (281, entidade)] {
                tag(&mut s, c, v);
            }
        }
        tag(&mut s, 0, "ENDSEC");
        s
    }

    /// O que nem o R2004 guarda, um aviso por tipo.
    fn avisos(&self) -> Vec<Mensagem> {
        [
            ("aviso.imagemSemArquivo", self.contas.imagens_sem_arquivo),
            ("aviso.imagemNaoGravada", self.contas.imagens_embutidas),
            ("aviso.grupoNaoGravado", self.contas.grupos_em_bloco),
            ("aviso.espessuraAproximada", self.contas.espessuras_trocadas),
            ("aviso.arco3dNaoGravado", self.contas.arcos_3d),
        ]
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(chave, n)| Mensagem::nova(chave).com("n", &n.to_string()))
        .collect()
    }
}

/// O nome do espaço do layout `i`: o ativo é `*Paper_Space`; os outros, `*Paper_Space0`, `*Paper_Space1`…
fn nome_do_espaco(i: usize) -> String {
    if i == 0 { "*Paper_Space".into() } else { format!("*Paper_Space{}", i - 1) }
}

/// Largura e altura de um PNG, JPEG, BMP ou GIF, lidas do começo do arquivo. O CAD que abrir o DXF confere com o arquivo.
/// shortcut: TIFF e os demais formatos caem no tamanho estimado, com aviso; ler o cabeçalho deles se aparecerem.
fn tamanho_em_pixels(caminho: &str) -> Option<(u32, u32)> {
    let mut f = std::fs::File::open(caminho).ok()?;
    let mut c = [0u8; 26];
    f.read_exact(&mut c).ok()?;
    let be = |b: &[u8]| b.iter().fold(0u32, |n, x| n << 8 | u32::from(*x));
    let le = |b: &[u8]| b.iter().rev().fold(0u32, |n, x| n << 8 | u32::from(*x));
    let (l, a) = match &c {
        [0x89, b'P', b'N', b'G', ..] => (be(&c[16..20]), be(&c[20..24])),
        [b'G', b'I', b'F', ..] => (le(&c[6..8]), le(&c[8..10])),
        // Altura negativa = imagem de cima para baixo.
        [b'B', b'M', ..] => (le(&c[18..22]), (le(&c[22..26]) as i32).unsigned_abs()),
        [0xFF, 0xD8, ..] => {
            f.seek(SeekFrom::Start(2)).ok()?;
            loop {
                // Cada trecho: FF, o tipo, e o tamanho (que inclui os dois bytes dele). O SOF traz altura e largura.
                let mut m = [0u8; 9];
                f.read_exact(&mut m).ok()?;
                if m[0] != 0xFF {
                    return None;
                }
                if matches!(m[1], 0xC0..=0xCF) && !matches!(m[1], 0xC4 | 0xC8 | 0xCC) {
                    break (be(&m[7..9]), be(&m[5..7]));
                }
                f.seek(SeekFrom::Current(i64::from(be(&m[2..4])) + 2 - 9)).ok()?;
            }
        }
        _ => return None,
    };
    (l > 0 && a > 0).then_some((l, a))
}

/// Grava o documento em DXF R2004. Devolve os bytes e os avisos do que nem ele guarda.
pub fn gravar(doc: &Documento) -> (Vec<u8>, Vec<Mensagem>) {
    let mut e = Escritor::novo(doc);
    e.tabelas();
    e.blocos();
    e.entidades();
    e.objetos();
    let mut s = e.inicio();
    s.push_str(&e.s);
    (s.into_bytes(), e.avisos())
}
