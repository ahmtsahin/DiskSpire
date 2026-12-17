//! Frame graph: shadow map, depth prepass, ambient occlusion, half resolution mirror of
//! the city, 4x multisampled HDR scene, sprites, bloom, grade and HUD.
use crate::{city::{World,SHADOW},draw::{Art,Patch,Vert,ATLAS},mesh,parts::Block,sign};
#[cfg(windows)]
use raw_window_handle::{RawDisplayHandle,RawWindowHandle,WindowsDisplayHandle,Win32WindowHandle};
use std::ops::Range;
use wgpu::*;
#[cfg(windows)]
type NativeWindow=isize;
#[cfg(unix)]
type NativeWindow=Option<std::sync::Arc<winit::window::Window>>;
const DEPTH:TextureFormat=TextureFormat::Depth32Float;
/// Internal resolution and whether the costly half resolution passes run.
const QUALITY:[(f32,bool);3]=[(1.,true),(0.8,true),(0.62,false)];
const PASSES:[&str;9]=["shadow","depth","AO","mirror","scene","resolve","sprites","bloom","post"];
struct Pipes{
    shadow:RenderPipeline,pre:RenderPipeline,pre_ground:RenderPipeline,ao:RenderPipeline,ao_blur:RenderPipeline,streak:RenderPipeline,
    mirror:RenderPipeline,mirror_sky:RenderPipeline,mirror_air:RenderPipeline,city:RenderPipeline,ground:RenderPipeline,sky:RenderPipeline,
    resolve:Option<RenderPipeline>,air:RenderPipeline,down_first:RenderPipeline,down:RenderPipeline,up:RenderPipeline,grade:RenderPipeline,hud:RenderPipeline
}
struct Layouts{frame:BindGroupLayout,scene:BindGroupLayout,post:BindGroupLayout,hud:BindGroupLayout}
/// Everything that depends on the window size.
struct Targets{
    size:(u32,u32),inner:(u32,u32),
    depth:TextureView,normal:TextureView,ao:[TextureView;2],mirror:TextureView,mirror_depth:TextureView,streaks:TextureView,
    color:TextureView,color_depth:TextureView,hdr:TextureView,bloom:Vec<TextureView>,
    scene:BindGroup,mirror_scene:BindGroup,occlude:BindGroup,blur:BindGroup,streak:BindGroup,resolve:BindGroup,down:Vec<BindGroup>,up:Vec<BindGroup>,grade:BindGroup,hud:BindGroup
}
struct Fixed{software:bool,gl:bool,refine:bool,noise:TextureView,signs:Texture,glyphs:Texture,shadow:TextureView,one:TextureView,far:TextureView,many:Option<TextureView>,
    wrap:Sampler,edge:Sampler,compare:Sampler,hud:Buffer}
struct Readback{
    read:Buffer,
    pending:Option<std::sync::mpsc::Receiver<Result<(),BufferAsyncError>>>,
    ambient:bool,software:bool,
}
struct Probe{set:QuerySet,resolve:Buffer,slots:[Readback;4],period:f32,sum:[f64;PASSES.len()],frames:u32}
impl Probe{
    // Do not serialize CPU and GPU every frame. Wait only when the caller
    // explicitly requests the final aggregate, otherwise drain ready slots.
    fn harvest(&mut self,dev:&Device,finish:bool){
        dev.poll(if finish{Maintain::Wait}else{Maintain::Poll});
        for slot in &mut self.slots{
            let Some(rx)=slot.pending.as_ref()else{continue};
            match rx.try_recv(){
                Err(std::sync::mpsc::TryRecvError::Empty)=>continue,
                Ok(Ok(()))=>{},
                _=>{slot.pending=None;continue}
            }
            slot.pending=None;
            {
                let data=slot.read.slice(..).get_mapped_range();
                let values:&[u64]=bytemuck::cast_slice(&data);
                for (i,total) in self.sum.iter_mut().enumerate(){
                    if (i==2&&!slot.ambient)||(slot.software&&matches!(i,0|1|3|5)){continue}
                    *total+=values[i*2+1].saturating_sub(values[i*2])as f64*self.period as f64*1e-6;
                }
            }
            slot.read.unmap();self.frames+=1;
        }
    }
}
pub struct Gpu{
    pub art:Art,pub name:String,
    dev:Device,q:Queue,surf:Option<Surface<'static>>,cfg:SurfaceConfiguration,off:Option<(Texture,Buffer,u32)>,
    pipes:Pipes,layouts:Layouts,fixed:Fixed,targets:Targets,hdr:TextureFormat,
    frame:Buffer,frame_group:BindGroup,objects:Buffer,verts:Buffer,shape:(Buffer,Buffer,[mesh::Range;3]),
    quality:usize,probe:Option<Probe>,revision:u64,pub last_upload:usize,
}
fn texture(dev:&Device,size:(u32,u32),format:TextureFormat,samples:u32,extra:TextureUsages)->Texture{
    dev.create_texture(&TextureDescriptor{label:None,size:Extent3d{width:size.0.max(1),height:size.1.max(1),depth_or_array_layers:1},
        mip_level_count:1,sample_count:samples,dimension:TextureDimension::D2,format,
        usage:TextureUsages::RENDER_ATTACHMENT|TextureUsages::TEXTURE_BINDING|extra,view_formats:&[]})
}
fn target(dev:&Device,size:(u32,u32),format:TextureFormat,samples:u32)->TextureView{
    texture(dev,size,format,samples,TextureUsages::empty()).create_view(&Default::default())
}
// EGL resolves multisample renderbuffers as part of the render pass.
fn attachment(dev:&Device,(width,height):(u32,u32),format:TextureFormat)->TextureView{
    dev.create_texture(&TextureDescriptor{label:None,size:Extent3d{width,height,depth_or_array_layers:1},
        mip_level_count:1,sample_count:4,dimension:TextureDimension::D2,format,
        usage:TextureUsages::RENDER_ATTACHMENT,view_formats:&[]}).create_view(&Default::default())
}
fn group(dev:&Device,layout:&BindGroupLayout,items:&[BindingResource])->BindGroup{
    let entries:Vec<_>=items.iter().enumerate().map(|(i,r)|BindGroupEntry{binding:i as u32,resource:r.clone()}).collect();
    dev.create_bind_group(&BindGroupDescriptor{label:None,layout,entries:&entries})
}
fn buffer(dev:&Device,size:u64,usage:BufferUsages)->Buffer{
    dev.create_buffer(&BufferDescriptor{label:None,size,usage:usage|BufferUsages::COPY_DST,mapped_at_creation:false})
}
impl Layouts{
    fn new(dev:&Device,gl:bool)->Self{
        let float=BindingType::Texture{sample_type:TextureSampleType::Float{filterable:true},view_dimension:TextureViewDimension::D2,multisampled:false};
        let depth=BindingType::Texture{sample_type:TextureSampleType::Depth,view_dimension:TextureViewDimension::D2,multisampled:false};
        let many=BindingType::Texture{sample_type:TextureSampleType::Float{filterable:false},view_dimension:TextureViewDimension::D2,multisampled:true};
        let uniform=BindingType::Buffer{ty:BufferBindingType::Uniform,has_dynamic_offset:false,min_binding_size:None};
        let linear=BindingType::Sampler(SamplerBindingType::Filtering);
        let make=|types:&[BindingType]|{
            let entries:Vec<_>=types.iter().enumerate().map(|(i,&ty)|BindGroupLayoutEntry{binding:i as u32,visibility:ShaderStages::VERTEX_FRAGMENT,ty,count:None}).collect();
            dev.create_bind_group_layout(&BindGroupLayoutDescriptor{label:None,entries:&entries})
        };
        let raw=if gl{BindingType::Texture{sample_type:TextureSampleType::Float{filterable:false},view_dimension:TextureViewDimension::D2,multisampled:false}}else{depth};
        Self{frame:make(&[uniform,float,linear,linear]),
            scene:make(&[depth,BindingType::Sampler(SamplerBindingType::Comparison),float,float,raw,float,float]),
            post:make(&[float,float,raw,many][..if gl{3}else{4}]),hud:make(&[uniform,float,float])}
    }
}
impl Pipes{
    fn new(dev:&Device,l:&Layouts,hdr:TextureFormat,screen:TextureFormat,software:bool,gl:bool)->Self{
        let common=include_str!("shader/common.wgsl");let city_src=include_str!("shader/city.wgsl");
        let module=|parts:&[&str]|dev.create_shader_module(ShaderModuleDescriptor{label:None,source:ShaderSource::Wgsl(parts.concat().into())});
        let mode=if software {"const SOFTWARE=true;\n"} else {"const SOFTWARE=false;\n"};
        let city=module(&[mode,common,city_src,include_str!("shader/ground.wgsl")]);
        let samples=if software{1}else{4};
        // GLSL uses an unfiltered float texture for raw Depth32Float reads.
        // The comparison sampler on the shadow map stays a depth binding.
        let depth_read=if gl {
            "var depthTex:texture_2d<f32>; fn read_depth(p:vec2i)->f32{return textureLoad(depthTex,p,0).x;}\n"
        }else{
            "var depthTex:texture_depth_2d; fn read_depth(p:vec2i)->f32{return textureLoad(depthTex,p,0);}\n"
        };
        let air=module(&[common,"@group(1) @binding(4) ",depth_read,include_str!("shader/air.wgsl")]);
        let post=module(&[common,"@group(1) @binding(2) ",depth_read,include_str!("shader/post.wgsl"),
            if gl{""}else{include_str!("shader/resolve.wgsl")}]);
        let hud=module(&[common,include_str!("shader/hud.wgsl")]);
        let layout=|g:&[&BindGroupLayout]|dev.create_pipeline_layout(&PipelineLayoutDescriptor{label:None,bind_group_layouts:g,push_constant_ranges:&[]});
        let(plain,scene,full,panel)=(layout(&[&l.frame]),layout(&[&l.frame,&l.scene]),layout(&[&l.frame,&l.post]),layout(&[&l.frame,&l.hud]));
        let vertex=vertex_attr_array![0=>Float32x3,1=>Float32x2,2=>Float32x3,3=>Float32];
        let instance=vertex_attr_array![4=>Float32x4,5=>Float32x4,6=>Float32x4,7=>Float32x4,8=>Float32x4];
        let glyph=vertex_attr_array![0=>Float32x2,1=>Float32x2,2=>Float32x4,3=>Float32,4=>Float32x4];
        let stride=|n:usize,step_mode|move|attributes|VertexBufferLayout{array_stride:n as u64,step_mode,attributes};
        let blocks=stride(std::mem::size_of::<Block>(),VertexStepMode::Instance)(&instance);
        let solid=[stride(std::mem::size_of::<mesh::Vtx>(),VertexStepMode::Vertex)(&vertex),blocks.clone()];
        let sprites=[blocks];let shapes=[stride(std::mem::size_of::<Vert>(),VertexStepMode::Vertex)(&glyph)];
        struct Recipe<'a>{m:&'a ShaderModule,l:&'a PipelineLayout,vs:&'a str,fs:Option<&'a str>,input:&'a [VertexBufferLayout<'a>],
            color:Option<(TextureFormat,Option<BlendState>)>,depth:Option<(bool,DepthBiasState)>,samples:u32,front:Option<FrontFace>}
        let build=|r:Recipe|{
            let targets=[r.color.map(|(format,blend)|ColorTargetState{format,blend,write_mask:ColorWrites::ALL})];
            dev.create_render_pipeline(&RenderPipelineDescriptor{
                label:Some(r.vs),layout:Some(r.l),vertex:VertexState{module:r.m,entry_point:Some(r.vs),buffers:r.input,compilation_options:Default::default()},
                fragment:r.fs.map(|f|FragmentState{module:r.m,entry_point:Some(f),targets:&targets,compilation_options:Default::default()}),
                primitive:PrimitiveState{front_face:r.front.unwrap_or(FrontFace::Cw),cull_mode:r.front.map(|_|Face::Back),..Default::default()},
                depth_stencil:r.depth.map(|(write,bias)|DepthStencilState{format:DEPTH,depth_write_enabled:write,depth_compare:CompareFunction::LessEqual,stencil:Default::default(),bias}),
                multisample:MultisampleState{count:r.samples,..Default::default()},multiview:None,cache:None
            })
        };
        let flat=DepthBiasState::default();let lift=DepthBiasState{constant:2,slope_scale:1.6,clamp:0.};
        let over=Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        // The displayed frame is mirrored, so outward faces are wound clockwise on screen.
        let(cw,ccw)=(Some(FrontFace::Cw),Some(FrontFace::Ccw));
        let normal=TextureFormat::Rgba8Unorm;let gray=TextureFormat::R8Unorm;
        let pass=|fs:&'static str,format,blend|Recipe{m:&post,l:&full,vs:"vs_full",fs:Some(fs),input:&[],color:Some((format,blend)),depth:None,samples:1,front:None};
        let recipes=[
            Recipe{m:&city,l:&plain,vs:"vs_shadow",fs:None,input:&solid,color:None,depth:Some((true,lift)),samples:1,front:None},
            Recipe{m:&city,l:&plain,vs:"vs_pre",fs:Some("fs_pre"),input:&solid,color:Some((normal,None)),depth:Some((true,flat)),samples:1,front:cw},
            Recipe{m:&city,l:&plain,vs:"vs_ground",fs:Some("fs_ground_pre"),input:&[],color:Some((normal,None)),depth:Some((true,flat)),samples:1,front:None},
            pass("fs_ao",gray,None),pass("fs_ao_blur",gray,None),pass("fs_streak",hdr,None),
            Recipe{m:&city,l:&scene,vs:"vs_mirror",fs:Some("fs_mirror"),input:&solid,color:Some((hdr,None)),depth:Some((true,flat)),samples:1,front:ccw},
            Recipe{m:&city,l:&plain,vs:"vs_sky",fs:Some("fs_sky_mirror"),input:&[],color:Some((hdr,None)),depth:Some((false,flat)),samples:1,front:None},
            Recipe{m:&air,l:&scene,vs:"vs_air_mirror",fs:Some("fs_air_mirror"),input:&sprites,color:Some((hdr,over)),depth:Some((false,flat)),samples:1,front:None},
            Recipe{m:&city,l:&scene,vs:"vs_main",fs:Some("fs_main"),input:&solid,color:Some((hdr,None)),depth:Some((true,flat)),samples,front:cw},
            Recipe{m:&city,l:&scene,vs:"vs_ground",fs:Some("fs_ground"),input:&[],color:Some((hdr,None)),depth:Some((true,flat)),samples,front:None},
            Recipe{m:&city,l:&plain,vs:"vs_sky",fs:Some("fs_sky"),input:&[],color:Some((hdr,None)),depth:Some((false,flat)),samples,front:None},
            Recipe{m:&air,l:&scene,vs:"vs_air",fs:Some("fs_air"),input:&sprites,color:Some((hdr,over)),depth:None,samples:1,front:None},
            pass("fs_down_first",hdr,None),pass("fs_down",hdr,None),pass("fs_up",hdr,Some(BlendState::ALPHA_BLENDING)),pass("fs_final",screen,None),
            Recipe{m:&hud,l:&panel,vs:"vs_hud",fs:Some("fs_hud"),input:&shapes,color:Some((screen,Some(BlendState::ALPHA_BLENDING))),depth:None,samples:1,front:None},
        ];
        // The driver compiles for a while, so let every pipeline use its own core.
        let build=&build;
        let resolve=(!gl).then(||build(pass("fs_resolve",hdr,None)));
        // EGL has a single context shared by the device.
        let mut done=if gl {recipes.into_iter().map(build).collect::<Vec<_>>()}else{std::thread::scope(|s|{
            let jobs:Vec<_>=recipes.into_iter().map(|r|s.spawn(move||build(r))).collect();
            jobs.into_iter().map(|j|j.join().unwrap_or_else(|e|std::panic::resume_unwind(e))).collect::<Vec<_>>()
        })}.into_iter();
        let mut next=||done.next().unwrap();
        Self{shadow:next(),pre:next(),pre_ground:next(),ao:next(),ao_blur:next(),streak:next(),mirror:next(),mirror_sky:next(),mirror_air:next(),city:next(),ground:next(),sky:next(),
            resolve,air:next(),down_first:next(),down:next(),up:next(),grade:next(),hud:next()}
    }
}
/// Only bound the internal 3D canvas for CPU Vulkan. The HUD, pointer
/// coordinates and the swap chain always use the physical window size.
fn canvas(size:(u32,u32),quality:usize,software:bool,refine:bool)->(u32,u32){
    let mut k=QUALITY[quality].0;
    if software {
        let pixels=if refine{[1600.*900.,1440.*810.,1280.*720.]}
                   else{[960.*540.,800.*450.,640.*360.]}[quality];
        k=k.min((pixels/(size.0 as f32*size.1 as f32)).sqrt());
    }
    (((size.0 as f32*k)as u32).max(8),((size.1 as f32*k)as u32).max(8))
}

#[cfg(test)]
#[test]
fn software_renderer_bounds_the_city_without_changing_hardware_resolution(){
    assert_eq!(canvas((1920,1080),2,true,false),(640,360));
    assert_eq!(canvas((3840,2160),0,true,false),(960,540));
    assert_eq!(canvas((1920,1080),0,false,false),(1920,1080));
    assert_eq!(canvas((1920,1080),2,false,false),(1190,669));
    assert_eq!(canvas((512,288),0,true,false),(512,288));
    assert_eq!(canvas((1900,990),2,true,true),(1178,613));
    assert_eq!(canvas((1900,990),0,false,false),(1900,990));
    assert_eq!(canvas((1900,990),0,false,true),(1900,990));
}

impl Targets{
    fn new(dev:&Device,l:&Layouts,f:&Fixed,hdr:TextureFormat,size:(u32,u32),quality:usize)->Self{
        let inner=canvas(size,quality,f.software,f.refine);let half=(inner.0.div_ceil(2),inner.1.div_ceil(2));
        let full=QUALITY[quality].1&&!f.software;
        let extra=if f.software{(1,1)}else{inner};
        let reflect=if f.software{(1,1)}else{half};
        let depth=target(dev,inner,DEPTH,1);let normal=target(dev,extra,TextureFormat::Rgba8Unorm,1);
        let area=if full{half}else{(1,1)};
        let ao=[target(dev,area,TextureFormat::R8Unorm,1),target(dev,area,TextureFormat::R8Unorm,1)];
        let mirror=target(dev,reflect,hdr,1);let mirror_depth=target(dev,reflect,DEPTH,1);let streaks=target(dev,reflect,hdr,1);
        let msaa=|format|if f.gl{attachment(dev,extra,format)}else{target(dev,extra,format,4)};
        let color=msaa(hdr);let color_depth=msaa(DEPTH);let sharp=target(dev,inner,hdr,1);
        let mut bloom=vec![];let mut at=half;
        while bloom.len()<7&&(bloom.is_empty()||at.0.min(at.1)>=6){bloom.push(target(dev,at,hdr,1));at=(at.0.div_ceil(2),at.1.div_ceil(2));}
        let signs=f.signs.create_view(&Default::default());let glyphs=f.glyphs.create_view(&Default::default());
        let view=BindingResource::TextureView;
        let scene=|ao,mirror,soft,z|group(dev,&l.scene,&[view(&f.shadow),BindingResource::Sampler(&f.compare),view(ao),view(mirror),view(z),view(&signs),view(soft)]);
        let post=|a,b,z,m|match m{
            Some(m)=>group(dev,&l.post,&[view(a),view(b),view(z),view(m)]),
            None=>group(dev,&l.post,&[view(a),view(b),view(z)])
        };
        let many=f.many.as_ref();
        Self{
            // A depth attachment cannot also be sampled by the same pass.
            scene:scene(if full{&ao[1]}else{&f.one},&mirror,&streaks,if f.software{&f.far}else{&depth}),
            mirror_scene:scene(&f.one,&f.one,&f.one,&depth),streak:post(&mirror,&f.one,&f.far,many),
            occlude:post(&normal,&f.one,&depth,many),blur:post(&ao[0],&f.one,&depth,many),resolve:post(&f.one,&f.one,&f.far,(!f.gl).then_some(&color)),
            down:(0..bloom.len()).map(|i|post(if i==0{&sharp}else{&bloom[i-1]},&f.one,&f.far,many)).collect(),
            up:(1..bloom.len()).map(|i|post(&bloom[i],&f.one,&f.far,many)).collect(),
            grade:post(&sharp,&bloom[0],&f.far,many),
            hud:group(dev,&l.hud,&[f.hud.as_entire_binding(),view(&glyphs),view(&bloom[2.min(bloom.len()-1)])]),
            size,inner,depth,normal,ao,mirror,mirror_depth,streaks,color,color_depth,hdr:sharp,bloom
        }
    }
}
impl Gpu{
    pub async fn new(window:NativeWindow,w:u32,h:u32,measure:bool,level:usize)->Result<Self,String>{
        #[cfg(windows)] let backends=Backends::DX12;
        #[cfg(target_os="linux")] let backends=Backends::VULKAN;
        #[cfg(target_os="macos")] let backends=Backends::METAL;
        #[cfg(target_os="linux")]
        if window.is_some() && crate::platform::bridge_enabled(){
            let attempt=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||
                pollster::block_on(Self::open(window.clone(),w,h,measure,level,Backends::GL))));
            match attempt {
                Ok(Ok(gpu))=>return Ok(gpu),
                Ok(Err(reason))=>eprintln!("DiskSpire: EGL unavailable ({reason}), using Vulkan."),
                Err(_)=>eprintln!("DiskSpire: EGL initialization failed, using Vulkan."),
            }
        }
        Self::open(window,w,h,measure,level,backends).await
    }
    async fn open(window:NativeWindow,w:u32,h:u32,measure:bool,level:usize,backends:Backends)->Result<Self,String>{
        let quality=level.min(QUALITY.len()-1);
        let inst=Instance::new(&InstanceDescriptor{backends,..Default::default()});
        #[cfg(windows)]
        let surf=if window==0{None}else{Some(unsafe{inst.create_surface_unsafe(SurfaceTargetUnsafe::RawHandle{
            raw_display_handle:RawDisplayHandle::Windows(WindowsDisplayHandle::new()),
            raw_window_handle:RawWindowHandle::Win32(Win32WindowHandle::new(std::num::NonZeroIsize::new(window).unwrap()))}).map_err(|e|e.to_string())?})};
        #[cfg(unix)]
        let surf=window.map(|w|inst.create_surface(w)).transpose().map_err(|e|e.to_string())?;
        let adapter=inst.request_adapter(&RequestAdapterOptions{power_preference:PowerPreference::HighPerformance,compatible_surface:surf.as_ref(),force_fallback_adapter:false}).await.ok_or(tr!(NoDx))?;
        let info=adapter.get_info();
        let name=info.name;
        let gl=info.backend==Backend::Gl;
        if gl {
            let lower=name.to_ascii_lowercase();
            if info.device_type==DeviceType::Cpu || ["llvmpipe","softpipe","basic render","swrast"].iter().any(|key|lower.contains(key)){
                return Err(name)
            }
            if !adapter.get_downlevel_capabilities().flags.contains(DownlevelFlags::BASE_VERTEX){
                return Err("GL base vertex support required".into())
            }
        }
        // Keep the full renderer on hardware and for every offscreen export.
        let software=cfg!(target_os="linux") && surf.is_some() && info.device_type==DeviceType::Cpu;
        if w.max(h)>adapter.limits().max_texture_dimension_2d{
            return Err(tr!(ImageLimit).into())
        }
        if surf.is_none() && (w as u64*4).next_multiple_of(256)*h as u64>Limits::default().max_buffer_size{
            return Err(tr!(ExportLimit).into())
        }
        let wanted=Features::RG11B10UFLOAT_RENDERABLE|if measure{Features::TIMESTAMP_QUERY}else{Features::empty()};
        let features=if gl{Features::empty()}else{adapter.features()&wanted};
        let limits=if gl{Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()).using_alignment(adapter.limits())}
            else{Limits{max_texture_dimension_2d:adapter.limits().max_texture_dimension_2d,..Limits::default()}};
        let(dev,q)=adapter.request_device(&DeviceDescriptor{label:None,required_features:features,required_limits:limits,memory_hints:MemoryHints::MemoryUsage},None).await.map_err(|e|e.to_string())?;
        if gl {for filter in [ErrorFilter::Internal,ErrorFilter::OutOfMemory,ErrorFilter::Validation]{dev.push_error_scope(filter);}}
        let packed=features.contains(Features::RG11B10UFLOAT_RENDERABLE);
        #[cfg(unix)]
        let packed={
            if ![DEPTH,TextureFormat::Rgba16Float].into_iter().all(|f|
                adapter.get_texture_format_features(f).flags.sample_count_supported(4)) {
                return Err("DiskSpire needs 4× MSAA on depth and HDR textures.".into());
            }
            packed && adapter.get_texture_format_features(TextureFormat::Rg11b10Ufloat).flags.sample_count_supported(4)
        };
        let hdr=if packed{TextureFormat::Rg11b10Ufloat}else{TextureFormat::Rgba16Float};
        let mut cfg=if let Some(s)=&surf{
            let mut cfg=s.get_default_config(&adapter,w,h).ok_or(tr!(NoFormat))?;
            let formats=s.get_capabilities(&adapter).formats;
            cfg.format=formats.iter().copied().find(|f|matches!(f,TextureFormat::Bgra8Unorm|TextureFormat::Rgba8Unorm))
                .or_else(||formats.iter().copied().find(|f|matches!(f,TextureFormat::Bgra8UnormSrgb|TextureFormat::Rgba8UnormSrgb)))
                .ok_or(tr!(BadColor))?;
            // Both the HUD and final shader already produce display-encoded colors.
            if cfg.format.is_srgb(){cfg.view_formats.push(cfg.format.remove_srgb_suffix());}
            cfg
        }else{SurfaceConfiguration{usage:TextureUsages::RENDER_ATTACHMENT,format:TextureFormat::Bgra8Unorm,width:w,height:h,present_mode:PresentMode::Fifo,alpha_mode:CompositeAlphaMode::Auto,view_formats:vec![],desired_maximum_frame_latency:2}};
        cfg.present_mode=PresentMode::Fifo;cfg.desired_maximum_frame_latency=if software{1}else{2};
        if let Some(s)=&surf{s.configure(&dev,&cfg);}
        let off=surf.is_none().then(||{
            let row=(w*4).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
            (texture(&dev,(w,h),cfg.format,1,TextureUsages::COPY_SRC),
            dev.create_buffer(&BufferDescriptor{label:None,size:(row*h)as u64,usage:BufferUsages::COPY_DST|BufferUsages::MAP_READ,mapped_at_creation:false}),row)
        });
        let layouts=Layouts::new(&dev,gl);let pipes=Pipes::new(&dev,&layouts,hdr,cfg.format.remove_srgb_suffix(),software,gl);
        let levels=mesh::noise();
        let noise=dev.create_texture(&TextureDescriptor{label:None,size:Extent3d{width:mesh::NOISE,height:mesh::NOISE,depth_or_array_layers:1},mip_level_count:levels.len()as u32,sample_count:1,
            dimension:TextureDimension::D2,format:TextureFormat::Rgba8Unorm,usage:TextureUsages::COPY_DST|TextureUsages::TEXTURE_BINDING,view_formats:&[]});
        for(i,(n,data))in levels.iter().enumerate(){
            q.write_texture(TexelCopyTextureInfo{mip_level:i as u32,..noise.as_image_copy()},data,TexelCopyBufferLayout{offset:0,bytes_per_row:Some(n*4),rows_per_image:None},Extent3d{width:*n,height:*n,depth_or_array_layers:1});
        }
        let sampler=|mode,compare|dev.create_sampler(&SamplerDescriptor{address_mode_u:mode,address_mode_v:mode,mag_filter:FilterMode::Linear,min_filter:FilterMode::Linear,mipmap_filter:FilterMode::Linear,compare,..Default::default()});
        let one=texture(&dev,(1,1),TextureFormat::R8Unorm,1,TextureUsages::COPY_DST);
        q.write_texture(one.as_image_copy(),&[255],TexelCopyBufferLayout{offset:0,bytes_per_row:Some(1),rows_per_image:None},one.size());
        let fixed=Fixed{noise:noise.create_view(&Default::default()),signs:texture(&dev,(sign::SIZE,sign::SIZE),TextureFormat::R8Unorm,1,TextureUsages::COPY_DST),
            software,glyphs:texture(&dev,(ATLAS,ATLAS),TextureFormat::R8Unorm,1,TextureUsages::COPY_DST),shadow:target(&dev,if software{(1,1)}else{(SHADOW,SHADOW)},DEPTH,1),
            gl,refine:false,one:one.create_view(&Default::default()),far:target(&dev,(1,1),DEPTH,1),many:(!gl).then(||target(&dev,(1,1),hdr,4)),
            wrap:sampler(AddressMode::Repeat,None),edge:sampler(AddressMode::ClampToEdge,None),compare:sampler(AddressMode::ClampToEdge,Some(CompareFunction::LessEqual)),
            hud:buffer(&dev,16,BufferUsages::UNIFORM)};
        let frame=buffer(&dev,std::mem::size_of::<crate::city::Frame>()as u64,BufferUsages::UNIFORM);
        let frame_group=group(&dev,&layouts.frame,&[frame.as_entire_binding(),BindingResource::TextureView(&fixed.noise),BindingResource::Sampler(&fixed.wrap),BindingResource::Sampler(&fixed.edge)]);
        let(v,i,ranges)=mesh::build(software);
        let points=buffer(&dev,std::mem::size_of_val(&v[..])as u64,BufferUsages::VERTEX);q.write_buffer(&points,0,bytemuck::cast_slice(&v));
        let order=buffer(&dev,(std::mem::size_of_val(&i[..])as u64).next_multiple_of(4),BufferUsages::INDEX);
        let mut i=i;if i.len()%2==1{i.push(0)}q.write_buffer(&order,0,bytemuck::cast_slice(&i));
        let targets=Targets::new(&dev,&layouts,&fixed,hdr,(w,h),quality);
        let probe=features.contains(Features::TIMESTAMP_QUERY).then(||{
            let n=PASSES.len()as u32*2;let size=n as u64*8;
            Probe{set:dev.create_query_set(&QuerySetDescriptor{label:None,ty:QueryType::Timestamp,count:n}),
                resolve:dev.create_buffer(&BufferDescriptor{label:None,size,usage:BufferUsages::QUERY_RESOLVE|BufferUsages::COPY_SRC,mapped_at_creation:false}),
                slots:std::array::from_fn(|_|Readback{
                    read:dev.create_buffer(&BufferDescriptor{label:None,size,usage:BufferUsages::COPY_DST|BufferUsages::MAP_READ,mapped_at_creation:false}),
                    pending:None,ambient:true,software}),
                period:q.get_timestamp_period(),sum:[0.;PASSES.len()],frames:0}
        });
        if gl {
            let mut first=None;
            for _ in 0..3{if let Some(e)=dev.pop_error_scope().await{first.get_or_insert(e);}}
            if let Some(e)=first{return Err(e.to_string())}
            eprintln!("DiskSpire · WSLg · {name}");
        }
        Ok(Self{art:Art::default(),name,surf,cfg,off,pipes,layouts,targets,hdr,frame,frame_group,
            objects:buffer(&dev,4<<20,BufferUsages::VERTEX),verts:buffer(&dev,2<<20,BufferUsages::VERTEX),shape:(points,order,ranges),quality,probe,fixed,dev,q,revision:0,last_upload:0})
    }
    pub fn set_quality(&mut self,level:usize){
        let level=level.min(QUALITY.len()-1);
        if level!=self.quality{self.quality=level;self.targets=Targets::new(&self.dev,&self.layouts,&self.fixed,self.hdr,self.targets.size,level);}
    }
    #[cfg(target_os="linux")]
    pub fn refine_software_view(&mut self,refine:bool){
        if !self.fixed.software || self.fixed.refine==refine {return}
        self.fixed.refine=refine;
        if self.targets.inner!=canvas(self.targets.size,self.quality,true,refine) {
            self.targets=Targets::new(&self.dev,&self.layouts,&self.fixed,self.hdr,self.targets.size,self.quality);
        }
    }
    pub fn resize(&mut self,w:u32,h:u32){
        if let Some(s)=&self.surf{if w>0&&h>0&&(self.cfg.width!=w||self.cfg.height!=h){
            self.cfg.width=w;self.cfg.height=h;s.configure(&self.dev,&self.cfg);
            self.targets=Targets::new(&self.dev,&self.layouts,&self.fixed,self.hdr,(w,h),self.quality);
        }}
    }
    fn upload(q:&Queue,to:&Texture,fresh:&mut Vec<Patch>){
        for p in fresh.drain(..){
            q.write_texture(TexelCopyTextureInfo{origin:Origin3d{x:p.x,y:p.y,z:0},..to.as_image_copy()},&p.data,
                TexelCopyBufferLayout{offset:0,bytes_per_row:Some(p.w),rows_per_image:None},Extent3d{width:p.w,height:p.h,depth_or_array_layers:1});
        }
    }
    fn reserve(dev:&Device,b:&mut Buffer,size:u64){
        if b.size()<size{*b=buffer(dev,size.next_power_of_two(),BufferUsages::VERTEX);}
    }
    pub fn render(&mut self,world:&mut World)->Result<bool,String>{
        let shown=if let Some(s)=&self.surf{
            match s.get_current_texture(){
                Ok(f)=>Some(f),
                Err(SurfaceError::Lost|SurfaceError::Outdated)=>{s.configure(&self.dev,&self.cfg);return Ok(false)},
                Err(SurfaceError::Timeout)=>return Ok(false),
                Err(e)=>return Err(e.to_string()),
            }
        }else{None};
        let dest=if let Some(f)=&shown{&f.texture}else{&self.off.as_ref().unwrap().0};
        let screen=dest.create_view(&TextureViewDescriptor{format:Some(self.cfg.format.remove_srgb_suffix()),..Default::default()});
        Self::upload(&self.q,&self.fixed.glyphs,&mut self.art.fresh);Self::upload(&self.q,&self.fixed.signs,&mut world.signs.fresh);
        // Stable parcels occupy a persistent prefix. Vehicles, debris and the HUD
        // change independently so only their suffix is uploaded on calm frames.
        let (s,c,n,f)=(&world.fixed,&world.casters,&world.near,&world.far);
        let lists:[&[Block];12]=[&s.cube,&c.cube,&s.tube,&c.tube,&s.leaf,&s.air,
                                 &n.cube,&f.cube,&n.tube,&f.tube,&n.leaf,&n.air];
        let step=std::mem::size_of::<Block>()as u64;
        let size=lists.iter().map(|l|l.len()as u64).sum::<u64>()*step;
        let changed=world.revision!=self.revision||size>self.objects.size();
        Self::reserve(&self.dev,&mut self.objects,size);
        let mut at=[0u32;13];self.last_upload=0;
        for (i,l) in lists.iter().enumerate(){
            if !l.is_empty()&&(i>=6||changed){
                self.q.write_buffer(&self.objects,at[i]as u64*step,bytemuck::cast_slice(l));
                self.last_upload+=l.len()*step as usize;
            }
            at[i+1]=at[i]+l.len()as u32;
        }
        self.revision=world.revision;
        let near=[0usize,6].map(|i|[at[i]..at[i+1],at[i+2]..at[i+3],at[i+4]..at[i+5]]);
        let all=[0usize,6].map(|i|[at[i]..at[i+2],at[i+2]..at[i+4],at[i+4]..at[i+5]]);
        let air=[at[5]..at[6],at[11]..at[12]];
        let bytes:&[u8]=bytemuck::cast_slice(&self.art.v);
        Self::reserve(&self.dev,&mut self.verts,bytes.len()as u64);
        if !bytes.is_empty(){self.q.write_buffer(&self.verts,0,bytes);}
        let(iw,ih)=self.targets.inner;let(w,h)=self.targets.size;
        world.frame.res=[iw as f32,ih as f32,1./iw as f32,1./ih as f32];world.frame.post[2]=w as f32;world.frame.post[3]=h as f32;
        let software=self.fixed.software;
        let mut uniforms=world.frame;
        if software { uniforms.look[2]=0.; uniforms.sunc[3]=0.; }
        self.q.write_buffer(&self.frame,0,bytemuck::bytes_of(&uniforms));
        self.q.write_buffer(&self.fixed.hud,0,bytemuck::cast_slice(&[self.art.w,self.art.h,1./w as f32,1./h as f32]));
        let mut enc=self.dev.create_command_encoder(&Default::default());
        let(p,t,frame)=(&self.pipes,&self.targets,&self.frame_group);let(points,order,ranges)=&self.shape;let slot=self.probe.as_mut().and_then(|p|{
            p.harvest(&self.dev,false);
            p.slots.iter().position(|v|v.pending.is_none())
        });
        let probe=self.probe.as_ref().filter(|_|slot.is_some());
        let stamp=|i:usize,first:bool,last:bool|probe.map(|p|RenderPassTimestampWrites{query_set:&p.set,
            beginning_of_pass_write_index:first.then_some(i as u32*2),end_of_pass_write_index:last.then_some(i as u32*2+1)}).filter(|_|first||last);
        let depth=|view,clear|Some(RenderPassDepthStencilAttachment{view,depth_ops:Some(Operations{load:if clear{LoadOp::Clear(1.)}else{LoadOp::Load},store:StoreOp::Store}),stencil_ops:None});
        fn color(view:&TextureView,load:LoadOp<Color>)->[Option<RenderPassColorAttachment<'_>>;1]{[Some(RenderPassColorAttachment{view,resolve_target:None,ops:Operations{load,store:StoreOp::Store}})]}
        let full=|enc:&mut CommandEncoder,view:&TextureView,load,pipe:&RenderPipeline,input:&BindGroup,time|{
            let mut r=enc.begin_render_pass(&RenderPassDescriptor{color_attachments:&color(view,load),timestamp_writes:time,..Default::default()});
            r.set_bind_group(0,frame,&[]);r.set_bind_group(1,input,&[]);r.set_pipeline(pipe);r.draw(0..3,0..1);
        };
        let clear=LoadOp::Clear(Color::BLACK);
        let objects=&self.objects;
        let solids=|r:&mut RenderPass<'_>,pipe:&RenderPipeline,parts:&[[Range<u32>;3];2]|{
            r.set_pipeline(pipe);r.set_vertex_buffer(0,points.slice(..));r.set_vertex_buffer(1,objects.slice(..));r.set_index_buffer(order.slice(..),IndexFormat::Uint16);
            for list in parts{for(m,part)in ranges.iter().zip(list){if !part.is_empty(){r.draw_indexed(m.first..m.first+m.count,m.base,part.clone());}}}
        };
        let sprites=|r:&mut RenderPass<'_>,pipe:&RenderPipeline|{
            r.set_pipeline(pipe);r.set_vertex_buffer(0,objects.slice(..));
            for range in &air{if !range.is_empty(){r.draw(0..6,range.clone());}}
        };
        if !software {
            let mut r=enc.begin_render_pass(&RenderPassDescriptor{color_attachments:&[],depth_stencil_attachment:depth(&self.fixed.shadow,true),timestamp_writes:stamp(0,true,true),..Default::default()});
            r.set_bind_group(0,frame,&[]);solids(&mut r,&p.shadow,&all);
        }
        if !software {
            let mut r=enc.begin_render_pass(&RenderPassDescriptor{color_attachments:&color(&t.normal,clear),depth_stencil_attachment:depth(&t.depth,true),timestamp_writes:stamp(1,true,true),..Default::default()});
            r.set_bind_group(0,frame,&[]);solids(&mut r,&p.pre,&near);r.set_pipeline(&p.pre_ground);r.draw(0..6,0..1);
        }
        if !software && QUALITY[self.quality].1{
            full(&mut enc,&t.ao[0],clear,&p.ao,&t.occlude,stamp(2,true,false));full(&mut enc,&t.ao[1],clear,&p.ao_blur,&t.blur,stamp(2,false,true));
        }
        if !software {
            let mut r=enc.begin_render_pass(&RenderPassDescriptor{color_attachments:&color(&t.mirror,clear),depth_stencil_attachment:depth(&t.mirror_depth,true),timestamp_writes:stamp(3,true,false),..Default::default()});
            r.set_bind_group(0,frame,&[]);r.set_bind_group(1,&t.mirror_scene,&[]);
            solids(&mut r,&p.mirror,&near);r.set_pipeline(&p.mirror_sky);r.draw(0..3,0..1);sprites(&mut r,&p.mirror_air);
        }
        if !software {full(&mut enc,&t.streaks,clear,&p.streak,&t.streak,stamp(3,false,true));}
        {
            // CPU Vulkan writes a single-sample color and depth image in one
            // pass. Sprites sample that same depth once the pass has ended.
            let (dst,z)=if software{(&t.hdr,&t.depth)}else{(&t.color,&t.color_depth)};
            let mut target=color(dst,clear);
            if self.fixed.gl {target[0].as_mut().unwrap().resolve_target=Some(&t.hdr);}
            let mut r=enc.begin_render_pass(&RenderPassDescriptor{color_attachments:&target,depth_stencil_attachment:depth(z,true),timestamp_writes:stamp(4,true,true),..Default::default()});
            r.set_bind_group(0,frame,&[]);r.set_bind_group(1,&t.scene,&[]);
            solids(&mut r,&p.city,&near);r.set_pipeline(&p.ground);r.draw(0..6,0..1);r.set_pipeline(&p.sky);r.draw(0..3,0..1);
        }
        if let Some(resolve)=p.resolve.as_ref().filter(|_|!software){full(&mut enc,&t.hdr,clear,resolve,&t.resolve,stamp(5,true,true));}
        {
            let mut r=enc.begin_render_pass(&RenderPassDescriptor{color_attachments:&color(&t.hdr,LoadOp::Load),timestamp_writes:stamp(6,true,true),..Default::default()});
            r.set_bind_group(0,frame,&[]);r.set_bind_group(1,if software{&t.mirror_scene}else{&t.scene},&[]);sprites(&mut r,&p.air);
        }
        for(i,view)in t.bloom.iter().enumerate(){full(&mut enc,view,clear,if i==0{&p.down_first}else{&p.down},&t.down[i],stamp(7,i==0,false));}
        for i in(0..t.bloom.len()-1).rev(){full(&mut enc,&t.bloom[i],LoadOp::Load,&p.up,&t.up[i],stamp(7,false,i==0));}
        {
            let mut r=enc.begin_render_pass(&RenderPassDescriptor{color_attachments:&color(&screen,clear),timestamp_writes:stamp(8,true,true),..Default::default()});
            r.set_bind_group(0,frame,&[]);r.set_bind_group(1,&t.grade,&[]);r.set_pipeline(&p.grade);r.draw(0..3,0..1);
            if !self.art.v.is_empty(){r.set_bind_group(1,&t.hud,&[]);r.set_pipeline(&p.hud);r.set_vertex_buffer(0,self.verts.slice(..));r.draw(0..self.art.v.len()as u32,0..1);}
        }
        if let (Some(p),Some(i))=(probe,slot){
            let read=&p.slots[i].read;
            enc.resolve_query_set(&p.set,0..PASSES.len()as u32*2,&p.resolve,0);
            enc.copy_buffer_to_buffer(&p.resolve,0,read,0,read.size());
        }
        if let Some((tx,b,row))=&self.off{
            enc.copy_texture_to_buffer(tx.as_image_copy(),TexelCopyBufferInfo{buffer:b,layout:TexelCopyBufferLayout{offset:0,bytes_per_row:Some(*row),rows_per_image:None}},tx.size());
        }
        self.q.submit([enc.finish()]);
        if let Some(f)=shown{f.present();}
        if let (Some(p),Some(i))=(&mut self.probe,slot){
            let (send,recv)=std::sync::mpsc::channel();
            let read=&mut p.slots[i];
            read.read.slice(..).map_async(MapMode::Read,move |r|{let _=send.send(r);});
            read.pending=Some(recv);read.ambient=!software && QUALITY[self.quality].1;
        }
        Ok(true)
    }
    /// Average GPU milliseconds per pass since the last call. Only available while measuring.
    pub fn timings(&mut self)->Option<String>{
        let p=self.probe.as_mut()?;p.harvest(&self.dev,true);if p.frames==0{return None}
        let n=p.frames as f64;let total=p.sum.iter().sum::<f64>()/n;
        let parts:Vec<_>=PASSES.iter().zip(p.sum).map(|(k,v)|format!("{k} {:.2}",v/n)).collect();
        p.sum=[0.;PASSES.len()];p.frames=0;Some(format!("GPU {total:.2} ms ({})",parts.join(", ")))
    }
    /// Passes the finished frame on row by row, without alignment padding.
    pub fn capture(&self,mut read:impl FnMut(&[u8])){
        let(_,b,row)=self.off.as_ref().unwrap();
        b.slice(..).map_async(MapMode::Read,|r|r.unwrap());self.dev.poll(Maintain::Wait);
        {
            let data=b.slice(..).get_mapped_range();let used=self.cfg.width as usize*4;
            if *row as usize==used{read(&data)}else{for line in data.chunks(*row as usize){read(&line[..used])}}
        }
        b.unmap();
    }
}
