//! Desenho do modelo na placa de vídeo, com o `wgpu` que o `eframe` já usa.
//!
//! A cada quadro, o controle é desenhado numa textura própria, com
//! profundidade e antisserrilhado de 4 amostras, e depois copiado para o
//! retângulo dele na janela. Assim o desenho 3D não depende de como a janela
//! do egui foi criada (sem profundidade e com uma amostra só, o padrão do
//! `eframe`).

use std::sync::Arc;

use eframe::egui_wgpu::wgpu::util::{DeviceExt as _, TextureDataOrder};
use eframe::egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor, wgpu};

use super::modelo::{Forma, Modelo};
use super::pose::{INSTANCIAS_POR_FORMA, Instancia};

/// Amostras do antisserrilhado.
const AMOSTRAS: u32 = 4;
/// Formato da textura onde o controle é desenhado.
const FORMATO_DA_COR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Formato da profundidade.
const FORMATO_DA_PROFUNDIDADE: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Bytes de um vértice: posição, normal, oclusão e altura.
const BYTES_DO_VERTICE: u64 = 32;
/// Bytes de uma instância: matriz, cor e parâmetros.
const BYTES_DA_INSTANCIA: u64 = 96;
/// Bytes do bloco de dados do quadro.
pub const BYTES_DO_QUADRO: usize = 64 + (12 + 11 + crate::relevo::LIMITE) * 16;
/// Lado máximo da textura do controle, em pixels.
const LADO_MAXIMO: u32 = 4096;

/// Cópia da textura do controle para a janela.
const COPIA: &str = r"
@group(0) @binding(0) var t_copia: texture_2d<f32>;
@group(0) @binding(1) var s_copia: sampler;

struct Saida {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_copia(@builtin(vertex_index) i: u32) -> Saida {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var s: Saida;
    s.clip = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    s.uv = uv;
    return s;
}

@fragment
fn fs_copia_gama(e: Saida) -> @location(0) vec4<f32> {
    return textureSample(t_copia, s_copia, e.uv);
}

fn para_linear(c: vec3<f32>) -> vec3<f32> {
    let baixo = c / 12.92;
    let alto = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(alto, baixo, c <= vec3<f32>(0.04045));
}

@fragment
fn fs_copia_linear(e: Saida) -> @location(0) vec4<f32> {
    let c = textureSample(t_copia, s_copia, e.uv);
    if (c.a <= 0.0) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(para_linear(c.rgb / c.a) * c.a, c.a);
}
";

/// Tudo o que fica na placa de vídeo entre um quadro e outro. Mora nos
/// recursos de pintura do `egui_wgpu`.
pub struct Recursos {
    pipeline_do_corpo: wgpu::RenderPipeline,
    pipeline_das_pecas: wgpu::RenderPipeline,
    pipeline_da_sombra: wgpu::RenderPipeline,
    pipeline_da_copia: wgpu::RenderPipeline,
    layout_do_quadro: wgpu::BindGroupLayout,
    layout_da_copia: wgpu::BindGroupLayout,
    quadro: wgpu::Buffer,
    instancias: wgpu::Buffer,
    amostrador: wgpu::Sampler,
    modelo: Option<Enviado>,
    alvo: Option<Alvo>,
}

/// O modelo já enviado à placa.
struct Enviado {
    /// Qual modelo foi enviado, para não mandar de novo.
    origem: Arc<Modelo>,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    /// Índices e primeiro vértice de cada forma.
    faixas: Vec<(std::ops::Range<u32>, i32)>,
    grupo: wgpu::BindGroup,
}

/// Texturas onde o controle é desenhado.
struct Alvo {
    tamanho: [u32; 2],
    cor: wgpu::TextureView,
    profundidade: wgpu::TextureView,
    resolvida: wgpu::TextureView,
    grupo_da_copia: wgpu::BindGroup,
}

impl Recursos {
    /// Cria os programas da placa. `formato_da_janela` é o formato da tela do
    /// `eframe`, que recebe a cópia.
    pub fn novos(device: &wgpu::Device, formato_da_janela: wgpu::TextureFormat) -> Self {
        let modulo = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("controle3d"),
            source: wgpu::ShaderSource::Wgsl(include_str!("sombreador.wgsl").into()),
        });
        let modulo_da_copia = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("controle3d_copia"),
            source: wgpu::ShaderSource::Wgsl(COPIA.into()),
        });

        let layout_do_quadro = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("controle3d_quadro"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                textura(1),
                amostrador(2),
            ],
        });
        let layout_da_copia = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("controle3d_copia"),
            entries: &[textura(0), amostrador(1)],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("controle3d"),
            bind_group_layouts: &[Some(&layout_do_quadro)],
            immediate_size: 0,
        });
        let layout_copia = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("controle3d_copia"),
            bind_group_layouts: &[Some(&layout_da_copia)],
            immediate_size: 0,
        });

        let atributos_do_vertice =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2];
        let atributos_da_instancia = wgpu::vertex_attr_array![
            3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4,
            7 => Float32x4, 8 => Float32x4
        ];
        let buffers = [
            Some(wgpu::VertexBufferLayout {
                array_stride: BYTES_DO_VERTICE,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &atributos_do_vertice,
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: BYTES_DA_INSTANCIA,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &atributos_da_instancia,
            }),
        ];

        let solido = |rotulo: &str, fragmento: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(rotulo),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &modulo,
                    entry_point: Some("vs_principal"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    // As peças espelhadas invertem o sentido dos triângulos.
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: FORMATO_DA_PROFUNDIDADE,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: AMOSTRAS,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &modulo,
                    entry_point: Some(fragmento),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: FORMATO_DA_COR,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline_do_corpo = solido("controle3d_corpo", "fs_corpo");
        let pipeline_das_pecas = solido("controle3d_pecas", "fs_pecas");

        let pipeline_da_sombra = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("controle3d_sombra"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &modulo,
                entry_point: Some("vs_sombra"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: FORMATO_DA_PROFUNDIDADE,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: AMOSTRAS,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &modulo,
                entry_point: Some("fs_sombra"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: FORMATO_DA_COR,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        // A janela do eframe tem uma amostra e não tem profundidade.
        let pipeline_da_copia = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("controle3d_copia"),
            layout: Some(&layout_copia),
            vertex: wgpu::VertexState {
                module: &modulo_da_copia,
                entry_point: Some("vs_copia"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &modulo_da_copia,
                entry_point: Some(if formato_da_janela.is_srgb() {
                    "fs_copia_linear"
                } else {
                    "fs_copia_gama"
                }),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: formato_da_janela,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let quadro = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("controle3d_quadro"),
            size: BYTES_DO_QUADRO as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let instancias = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("controle3d_instancias"),
            size: BYTES_DA_INSTANCIA * u64::from(INSTANCIAS_POR_FORMA[8].2),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let amostrador = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("controle3d"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        Self {
            pipeline_do_corpo,
            pipeline_das_pecas,
            pipeline_da_sombra,
            pipeline_da_copia,
            layout_do_quadro,
            layout_da_copia,
            quadro,
            instancias,
            amostrador,
            modelo: None,
            alvo: None,
        }
    }

    fn enviar_modelo(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, modelo: &Arc<Modelo>) {
        if self
            .modelo
            .as_ref()
            .is_some_and(|enviado| Arc::ptr_eq(&enviado.origem, modelo))
        {
            return;
        }
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut faixas = Vec::new();
        let mut primeiro_vertice = 0i32;
        let mut primeiro_indice = 0u32;
        for malha in &modelo.malhas {
            for v in &malha.vertices {
                for valor in [
                    v.posicao.x,
                    v.posicao.y,
                    v.posicao.z,
                    v.normal.x,
                    v.normal.y,
                    v.normal.z,
                    v.oclusao,
                    v.altura,
                ] {
                    vertices.extend_from_slice(&valor.to_ne_bytes());
                }
            }
            for &indice in &malha.indices {
                indices.extend_from_slice(&indice.to_ne_bytes());
            }
            let quantos = malha.indices.len() as u32;
            faixas.push((primeiro_indice..primeiro_indice + quantos, primeiro_vertice));
            primeiro_indice += quantos;
            primeiro_vertice += malha.vertices.len() as i32;
        }
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("controle3d_vertices"),
            contents: &vertices,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("controle3d_indices"),
            contents: &indices,
            usage: wgpu::BufferUsages::INDEX,
        });

        let campo = &modelo.campo;
        let mut texeis = Vec::with_capacity(campo.dados.len() * 8);
        for amostra in &campo.dados {
            for valor in amostra {
                texeis.extend_from_slice(&meio_float(*valor).to_ne_bytes());
            }
        }
        let textura = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("controle3d_campo"),
                size: wgpu::Extent3d {
                    width: campo.largura as u32,
                    height: campo.altura as u32,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            TextureDataOrder::LayerMajor,
            &texeis,
        );
        let vista = textura.create_view(&wgpu::TextureViewDescriptor::default());
        let grupo = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("controle3d_quadro"),
            layout: &self.layout_do_quadro,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.quadro.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&vista),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.amostrador),
                },
            ],
        });
        self.modelo = Some(Enviado {
            origem: Arc::clone(modelo),
            vertices,
            indices,
            faixas,
            grupo,
        });
    }

    fn preparar_alvo(&mut self, device: &wgpu::Device, tamanho: [u32; 2]) {
        if self
            .alvo
            .as_ref()
            .is_some_and(|alvo| alvo.tamanho == tamanho)
        {
            return;
        }
        let criar = |rotulo: &str, formato: wgpu::TextureFormat, amostras: u32, uso| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(rotulo),
                    size: wgpu::Extent3d {
                        width: tamanho[0],
                        height: tamanho[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: amostras,
                    dimension: wgpu::TextureDimension::D2,
                    format: formato,
                    usage: uso,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let cor = criar(
            "controle3d_cor",
            FORMATO_DA_COR,
            AMOSTRAS,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let profundidade = criar(
            "controle3d_profundidade",
            FORMATO_DA_PROFUNDIDADE,
            AMOSTRAS,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let resolvida = criar(
            "controle3d_resolvida",
            FORMATO_DA_COR,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let grupo_da_copia = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("controle3d_copia"),
            layout: &self.layout_da_copia,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&resolvida),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.amostrador),
                },
            ],
        });
        self.alvo = Some(Alvo {
            tamanho,
            cor,
            profundidade,
            resolvida,
            grupo_da_copia,
        });
    }
}

fn textura(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn amostrador(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

/// Um quadro do controle: o que a placa precisa para desenhar.
pub struct Pintura {
    /// O modelo, montado uma vez só.
    pub modelo: Arc<Modelo>,
    /// Bloco de dados do quadro, já em bytes.
    pub quadro: Vec<u8>,
    /// As instâncias, já em bytes.
    pub instancias: Vec<u8>,
    /// Tamanho do retângulo do controle, em pixels.
    pub tamanho: [u32; 2],
}

impl Pintura {
    /// Põe as instâncias em bytes, na ordem dos atributos do sombreador.
    pub fn bytes_das_instancias(lista: &[Instancia]) -> Vec<u8> {
        let mut saida = Vec::with_capacity(lista.len() * BYTES_DA_INSTANCIA as usize);
        for instancia in lista {
            for coluna in instancia.modelo.0 {
                for valor in coluna {
                    saida.extend_from_slice(&valor.to_ne_bytes());
                }
            }
            for valor in instancia.cor.into_iter().chain(instancia.parametros) {
                saida.extend_from_slice(&valor.to_ne_bytes());
            }
        }
        saida
    }
}

impl CallbackTrait for Pintura {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _tela: &ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        recursos: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(r) = recursos.get_mut::<Recursos>() else {
            return Vec::new();
        };
        let tamanho = self.tamanho.map(|lado| lado.clamp(1, LADO_MAXIMO));
        r.enviar_modelo(device, queue, &self.modelo);
        r.preparar_alvo(device, tamanho);
        queue.write_buffer(&r.quadro, 0, &self.quadro);
        queue.write_buffer(&r.instancias, 0, &self.instancias);
        let (Some(enviado), Some(alvo)) = (&r.modelo, &r.alvo) else {
            return Vec::new();
        };

        let mut passo = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("controle3d"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &alvo.cor,
                resolve_target: Some(&alvo.resolvida),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Discard,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &alvo.profundidade,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        passo.set_bind_group(0, &enviado.grupo, &[]);
        passo.set_vertex_buffer(0, enviado.vertices.slice(..));
        passo.set_vertex_buffer(1, r.instancias.slice(..));
        passo.set_index_buffer(enviado.indices.slice(..), wgpu::IndexFormat::Uint32);

        passo.set_pipeline(&r.pipeline_da_sombra);
        passo.draw(0..6, 0..1);
        for (forma, inicio, fim) in INSTANCIAS_POR_FORMA {
            let pipeline = if forma == Forma::Corpo {
                &r.pipeline_do_corpo
            } else {
                &r.pipeline_das_pecas
            };
            passo.set_pipeline(pipeline);
            let (indices, base) = enviado.faixas[forma as usize].clone();
            passo.draw_indexed(indices, base, inicio..fim);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: eframe::egui::PaintCallbackInfo,
        passo: &mut wgpu::RenderPass<'static>,
        recursos: &CallbackResources,
    ) {
        let Some(alvo) = recursos
            .get::<Recursos>()
            .and_then(|r| r.alvo.as_ref().map(|a| (r, a)))
        else {
            return;
        };
        let (r, alvo) = alvo;
        passo.set_pipeline(&r.pipeline_da_copia);
        passo.set_bind_group(0, &alvo.grupo_da_copia, &[]);
        passo.draw(0..3, 0..1);
    }
}

/// `f32` para meia precisão (IEEE 754 binary16), com arredondamento.
fn meio_float(valor: f32) -> u16 {
    let valor = if valor.is_nan() {
        0.0
    } else {
        valor.clamp(-65_000.0, 65_000.0)
    };
    let bits = valor.to_bits();
    let sinal = ((bits >> 16) & 0x8000) as u16;
    let expoente = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let mantissa = bits & 0x7f_ffff;
    if expoente <= 0 {
        if expoente < -10 {
            return sinal;
        }
        let completa = mantissa | 0x80_0000;
        let deslocamento = (14 - expoente) as u32;
        let arredondada = (completa + (1 << (deslocamento - 1))) >> deslocamento;
        return sinal | arredondada as u16;
    }
    let corpo = ((expoente as u32) << 10) + ((mantissa + 0x1000) >> 13);
    sinal | corpo as u16
}

#[cfg(test)]
mod testes {
    use eframe::egui_wgpu::wgpu::naga;

    use super::*;

    #[test]
    fn os_sombreadores_sao_validos() {
        for fonte in [include_str!("sombreador.wgsl"), COPIA] {
            let modulo = naga::front::wgsl::parse_str(fonte)
                .unwrap_or_else(|e| panic!("{}", e.emit_to_string(fonte)));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::default(),
            )
            .validate(&modulo)
            .unwrap_or_else(|e| panic!("{e:?}"));
        }
    }

    #[test]
    fn meia_precisao() {
        assert_eq!(meio_float(0.0), 0x0000);
        assert_eq!(meio_float(1.0), 0x3C00);
        assert_eq!(meio_float(-2.0), 0xC000);
        assert_eq!(meio_float(0.5), 0x3800);
        assert_eq!(meio_float(1e9), 0x7BEF);
        assert_eq!(meio_float(f32::NAN), 0x0000);
        // Números bem pequenos viram subnormais.
        assert_eq!(meio_float(2.0f32.powi(-24)), 0x0001);
    }

    #[test]
    fn os_bytes_seguem_os_tamanhos_do_sombreador() {
        let instancia = Instancia {
            modelo: super::super::vetor::M4::IDENTIDADE,
            cor: [1.0; 4],
            parametros: [0.0; 4],
        };
        let bytes = Pintura::bytes_das_instancias(&[instancia, instancia]);
        assert_eq!(bytes.len() as u64, 2 * BYTES_DA_INSTANCIA);
    }
}
