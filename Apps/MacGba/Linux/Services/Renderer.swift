import GbaKit
import CGtk
import Foundation

/// Draws the console's picture with OpenGL, letterboxed at its screen's shape: the Mac's Metal, line for line.
@MainActor
final class Renderer {
    private var program: GLuint = 0, vertices: GLuint = 0, texture: GLuint = 0
    private var made = false
    private var uniforms: [String: GLint] = [:]
    private var shown: UInt64 = .max, shownAt: UInt64 = .max
    private weak var showing: EmulatorHost?
    /// Whose picture the window last had.
    private(set) weak var drawn: EmulatorHost?
    private(set) var failure: String?

    static func place(shown a: Double, in s: CGSize) -> CGRect {
        var w = s.width, h = s.width / a
        if h > s.height { h = s.height; w = h * a }
        return CGRect(x: (s.width - w) / 2, y: (s.height - h) / 2, width: w, height: h)
    }

    // (All of it's done with the area's context current.)
    func setUp() {
        let header = linux_gl_is_es() != 0 ? "#version 300 es\nprecision highp float;\nprecision highp int;\n" : "#version 150\n"
        guard let v = compile(GLenum(GL_VERTEX_SHADER), header + Self.vertexShader), let f = compile(GLenum(GL_FRAGMENT_SHADER), header + Self.fragmentShader) else { return }
        program = linux_gl_create_program()
        linux_gl_attach_shader(program, v)
        linux_gl_attach_shader(program, f)
        linux_gl_link_program(program)
        linux_gl_delete_shader(v)
        linux_gl_delete_shader(f)
        guard linux_gl_program_ok(program) != 0 else { return fail { linux_gl_program_log(program, $0, $1) } }
        vertices = linux_gl_gen_vertex_array()
        texture = linux_gl_gen_texture()
        linux_gl_bind_texture(0, texture)
        linux_gl_texture_parameters()
        (made, showing) = (false, nil)
    }
    func tearDown() {
        if program != 0 { linux_gl_delete_program(program) }
        if texture != 0 { linux_gl_delete_texture(texture) }
        if vertices != 0 { linux_gl_delete_vertex_array(vertices) }
        (program, texture, vertices) = (0, 0, 0)
    }
    private func compile(_ type: GLenum, _ source: String) -> GLuint? {
        let s = linux_gl_create_shader(type)
        linux_gl_shader_source(s, source)
        linux_gl_compile_shader(s)
        guard linux_gl_shader_ok(s) != 0 else { fail { linux_gl_shader_log(s, $0, $1) }; linux_gl_delete_shader(s); return nil }
        return s
    }
    private func fail(_ log: (UnsafeMutablePointer<CChar>, GLsizei) -> Void) {
        var b = [CChar](repeating: 0, count: 4096)
        b.withUnsafeMutableBufferPointer { log($0.baseAddress!, GLsizei($0.count)) }
        failure = String(cString: b)
        NSLog("\(App.name): OpenGL: \(failure!)")
    }

    /// Whether there's something it hasn't drawn.
    var isBehind: Bool {
        let h = Machine.shared.host
        return h !== showing || h.map { let p = $0.published; return p.picture.number != shown || p.now != shownAt } ?? false
    }
    private func set(_ n: String, _ v: Int) { linux_gl_uniform1i(at(n), GLint(v)) }
    private func set(_ n: String, _ v: Double) { linux_gl_uniform1f(at(n), GLfloat(v)) }
    private func at(_ n: String) -> GLint {
        if let l = uniforms[n] { return l }
        let l = linux_gl_uniform_location(program, n)
        uniforms[n] = l
        return l
    }

    func draw(width: Int, height: Int) {
        linux_gl_viewport(0, 0, GLsizei(width), GLsizei(height))
        linux_gl_clear(0, 0, 0)
        let host = Machine.shared.host
        let new = host !== showing
        showing = host
        drawn = host
        guard program != 0, let p = host?.published else { return }
        linux_gl_bind_texture(0, texture)
        if new || p.picture.number != shown || p.now != shownAt {
            let f = p.picture
            (shown, shownAt) = (f.number, p.now)
            f.pixels.withUnsafeBytes { b in
                if made { linux_gl_texture_subimage(GLsizei(f.width), GLsizei(f.height), b.baseAddress) } else {
                    linux_gl_texture_image(GLsizei(f.width), GLsizei(f.height), b.baseAddress)
                    made = true
                }
            }
        }
        let r = Self.place(shown: Picture.aspect, in: CGSize(width: width, height: height))
        linux_gl_viewport(GLint(r.minX.rounded()), GLint(r.minY.rounded()), GLsizei(r.width.rounded()), GLsizei(r.height.rounded()))
        linux_gl_use_program(program)
        set("t", 0)
        settings(perDot: r.height / Double(Picture.height))
        linux_gl_bind_vertex_array(vertices)
        linux_gl_draw_quad()
        linux_gl_bind_vertex_array(0)
        linux_gl_use_program(0)
    }

    /// What the shader's told, besides the picture.
    private func settings(perDot: Double) {
        let s = AppSettings.shared
        let style = switch s.displayStyle { case .sharp: 0; case .smooth: 1; case .lcd: 2 }
        set("style", style)
        set("dulled", s.screenColours ? 1 : 0)
        set("perDot", perDot)
    }

    /// The picture as the window would show it.
    func image(width: Int, height: Int) -> CGImage? {
        guard program != 0 else { return nil }
        ConsoleWindow.area?.makeCurrent()
        let old = linux_gl_framebuffer_binding()
        var target: GLuint = 0
        let f = linux_gl_offscreen(GLsizei(width), GLsizei(height), &target)
        defer { linux_gl_delete_offscreen(f, target, old) }
        draw(width: width, height: height)
        var px = [UInt32](repeating: 0, count: width * height)
        px.withUnsafeMutableBytes { linux_gl_read_pixels(0, 0, GLsizei(width), GLsizei(height), $0.baseAddress) }
        // (From the bottom up.)
        return CGImage(width: width, height: height, pixels: (0..<height).reversed().flatMap { px[$0 * width..<($0 + 1) * width] })
    }

    private static let vertexShader = """
    out vec2 uv;
    void main() {
        vec2 c = vec2((gl_VertexID & 1) == 0 ? -1.0 : 1.0, gl_VertexID < 2 ? -1.0 : 1.0);
        gl_Position = vec4(c, 0.0, 1.0);
        uv = vec2((c.x + 1.0) * 0.5, (1.0 - c.y) * 0.5);
    }
    """

    private static let fragmentShader = """
    in vec2 uv;
    out vec4 result;
    uniform sampler2D t;
    uniform int style, dulled;
    uniform float perDot;
    #define saturate(x) clamp(x, 0.0, 1.0)

    // Whole pixels, with only their edges blended: no shimmer at odd sizes.
    vec2 crisp(vec2 at, vec2 size) {
        vec2 p = at * size, seam = floor(p + 0.5), w = fwidth(p);
        return (seam + clamp((p - seam) / w, -0.5, 0.5)) / size;
    }
    // What the console's own screen made of a colour: dark, and with each a little of the others'.
    vec3 onItsScreen(vec3 c) {
        c = pow(c, vec3(2.7));
        c = vec3(c.r * 0.84 + c.g * 0.18 - c.b * 0.02, c.r * 0.09 + c.g * 0.67 + c.b * 0.24, c.r * 0.15 + c.g * 0.10 + c.b * 0.75);
        return pow(saturate(c), vec3(1.0 / 2.2));
    }

    void main() {
        vec2 size = vec2(textureSize(t, 0));
        vec3 c = texture(t, style == 1 ? uv : crisp(uv, size)).rgb;
        if (dulled == 1) { c = onItsScreen(c); }
        // Each dot's three stripes, side by side, with a dark line round the lot. They need room to be seen.
        float strength = style == 2 ? saturate((perDot - 2.0) / 2.0) : 0.0;
        if (strength > 0.0) {
            vec2 p = fract(uv * size);
            float w = 1.0 / perDot;
            float across = smoothstep(0.0, 0.10 + w * 0.5, p.x) * smoothstep(0.0, 0.10 + w * 0.5, 1.0 - p.x);
            float down = smoothstep(0.0, 0.12 + w * 0.5, p.y) * smoothstep(0.0, 0.12 + w * 0.5, 1.0 - p.y);
            vec3 stripe = 0.80 + 0.34 * saturate(1.0 - 2.2 * abs(p.x - vec3(1.0, 3.0, 5.0) / 6.0));
            vec3 lit = pow(c, vec3(2.2)) * stripe * (0.52 + 0.48 * across) * (0.45 + 0.55 * down) * 1.34;
            // (Never quite black: there's a light on it.)
            c = mix(c, pow(saturate(lit + 0.003), vec3(1.0 / 2.2)), strength);
        }
        result = vec4(c, 1.0);
    }
    """
}
