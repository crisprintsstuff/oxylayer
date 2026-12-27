//! Local, lockstep child protocol. Both ends pin egui and the target architecture.
//! Control messages use MessagePack. The large GPU buffers travel as native bytes.
#![forbid(unsafe_code)]
use egui::{
    epaint::{ImageDelta, Primitive, Vertex},
    Color32, ColorImage, ImageData, Mesh, PlatformOutput, RawInput, Rect, TextureId,
    TextureOptions,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    path::PathBuf,
    time::Duration,
};

pub const API: &str = "v1";

#[derive(Serialize, Deserialize)]
pub enum Request {
    Start {
        limit: usize,
        gpu: bool,
        files: Vec<PathBuf>,
    },
    Paint(Box<RawInput>, Vec<PathBuf>),
    Idle,
    Save,
    Close,
}

pub fn send(w: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    rmp_serde::encode::write(w, value).map_err(io::Error::other)?;
    w.flush()
}
pub fn receive<T: DeserializeOwned>(r: &mut impl Read) -> io::Result<T> {
    rmp_serde::from_read(r).map_err(io::Error::other)
}

#[derive(Serialize, Deserialize)]
enum Packet {
    Image(TextureId, TextureOptions, Option<[usize; 2]>, [usize; 2]),
    Draw(TextureId, Rect, usize, usize),
    Free(TextureId),
    End(Box<PlatformOutput>, Duration),
}

// Keep one buffered writer for the frame. Flushing per mesh costs a syscall each.
pub fn write_frame(
    w: &mut impl Write,
    ctx: &egui::Context,
    mut out: egui::FullOutput,
) -> io::Result<()> {
    fn header(w: &mut impl Write, p: Packet) -> io::Result<()> {
        rmp_serde::encode::write(w, &p).map_err(io::Error::other)
    }
    let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    for (id, changes) in out.textures_delta.set.drain() {
        for d in changes {
            let ImageData::Color(image) = d.image;
            header(w, Packet::Image(id, d.options, d.pos, image.size))?;
            w.write_all(bytemuck::cast_slice(&image.pixels))?;
        }
    }
    for clipped in ctx.tessellate(out.shapes, out.pixels_per_point) {
        let Primitive::Mesh(m) = clipped.primitive else {
            return Err(io::Error::other("unsupported GPU callback"));
        };
        header(
            w,
            Packet::Draw(
                m.texture_id,
                clipped.clip_rect,
                m.indices.len(),
                m.vertices.len(),
            ),
        )?;
        w.write_all(bytemuck::cast_slice(&m.indices))?;
        w.write_all(bytemuck::cast_slice(&m.vertices))?;
    }
    for id in out.textures_delta.free.drain() {
        header(w, Packet::Free(id))?;
    }
    out.platform_output.num_completed_passes = 0;
    send(w, &Packet::End(Box::new(out.platform_output), delay))
}

pub trait Renderer {
    fn upload(&mut self, id: TextureId, delta: ImageDelta) -> io::Result<()>;
    fn draw(&mut self, clip: Rect, mesh: Mesh) -> io::Result<()>;
    fn free(&mut self, id: TextureId);
}

fn buffer<T: bytemuck::Pod>(r: &mut impl Read, count: usize) -> io::Result<Vec<T>> {
    if count > (1 << 30) / size_of::<T>() {
        return Err(io::Error::other("oversized buffer"));
    }
    let mut data = vec![T::zeroed(); count];
    r.read_exact(bytemuck::cast_slice_mut(&mut data))?;
    Ok(data)
}

pub fn read_frame(
    r: &mut impl Read,
    renderer: &mut impl Renderer,
) -> io::Result<(PlatformOutput, Duration)> {
    loop {
        match receive(r)? {
            Packet::Image(id, options, pos, size) => {
                let n = size[0]
                    .checked_mul(size[1])
                    .ok_or_else(|| io::Error::other("bad image size"))?;
                let image = ColorImage::new(size, buffer::<Color32>(r, n)?);
                renderer.upload(
                    id,
                    ImageDelta {
                        image: image.into(),
                        options,
                        pos,
                    },
                )?;
            }
            Packet::Draw(texture_id, clip, i, v) => {
                let indices = buffer::<u32>(r, i)?;
                let vertices = buffer::<Vertex>(r, v)?;
                renderer.draw(
                    clip,
                    Mesh {
                        indices,
                        vertices,
                        texture_id,
                    },
                )?;
            }
            Packet::Free(id) => renderer.free(id),
            Packet::End(output, delay) => return Ok((*output, delay)),
        }
    }
}
