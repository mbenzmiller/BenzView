import sys

path = "src/viewer.rs"
with open(path, "r") as f:
    content = f.read()

lines = content.splitlines(keepends=True)
new_lines = []
i = 0
found_poll = False

while i < len(lines):
    if "pub fn poll_decoded" in lines[i] and not found_poll:
        # We found the start of the broken poll_decoded.
        # Let's replace it with a clean version.
        poll_decoded_content = """    pub fn poll_decoded(&mut self, ctx: &egui::Context) {
        while let Ok((gen, idx, res)) = self.result_rx.try_recv() {
            self.in_flight.remove(&(gen, idx));
            if gen != self.generation {
                continue;
            }
            match res {
                Ok(payload) => {
                    match payload {
                        DecodedPayload::Static(color_image) => {
                            let tex = ctx.load_texture(format!("page_{}", idx), color_image, egui::TextureOptions::LINEAR);
                            self.cache.insert(idx, tex);
                        }
                        DecodedPayload::Animated(frames) => {
                            let mut animated_frames = Vec::new();
                            for (color_image, delay) in frames {
                                let tex = ctx.load_texture(format!("page_{}_f", idx), color_image, egui::TextureOptions::LINEAR);
                                animated_frames.push((tex, delay));
                            }
                            if let Some(first_frame) = animated_frames.first() {
                                self.cache.insert(idx, first_frame.0.clone());
                            }
                            let anim = AnimatedGif {
                                frames: animated_frames,
                                current_frame: 0,
                                last_frame_time: std::time::Instant::now(),
                            };
                            self.gif_cache.insert(idx, anim);
                        }
                    }
                }
                Err(_err) => {
                    // For now, just ignore errors
                }
            }
        }
    }
"""
        new_lines.append(poll_decoded_content)
        found_poll = True
        # Skip until next function or end of file
        i += 1
        while i < len(lines):
            if (lines[i].startswith("    pub fn ") or lines[i].startswith("    fn ")) and not lines[i].strip().startswith("//"):
                # This might be the next function. Check if it's inside an impl block.
                # In our case, we know `next_page` follows poll_decoded.
                if "next_page" in lines[i]:
                    break
                else:
                    # It's another function, so we've gone too far or this is it.
                    # But let's assume it's the end of the broken block.
                    break
            i += 1
        continue # The outer loop will increment i if not done by inner loop? No, let's handle it carefully.
    else:
        new_lines.append(lines[i])
        i += 1

# After attempting this, I realize my logic is a bit flawed.
# Let me try a simpler approach: Replace the ENTIRE content from line 371 to 465 with a clean version.
# I'll use the fact that the file is relatively small.

# Let's just redo the WHOLE thing by reading the whole file, 
# finding where get_or_decode_page starts and poll_decoded ends, 
# and replacing that whole range with the correct code.
