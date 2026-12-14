pub fn resource_path(name: &str) -> String {
    format!("/dev/samsterzero/mind/icons/scalable/actions/{name}-symbolic.svg")
}

pub fn from_resource(resource_path: &str) -> gtk::Svg {
    gtk::Svg::from_resource(resource_path)
}

pub fn sized_image(name: &str, pixel_size: i32) -> gtk::Image {
    let svg = from_resource(&resource_path(name));
    let image = gtk::Image::from_paintable(Some(&svg));
    image.set_pixel_size(pixel_size);
    image
}

pub fn image(name: &str) -> gtk::Image {
    sized_image(name, 16)
}

pub fn dbms_resource_path(name: &str) -> String {
    format!("/dev/samsterzero/mind/icons/dbms/{name}.svg")
}

pub fn dbms_image(name: &str, pixel_size: i32) -> gtk::Image {
    let image = gtk::Image::from_resource(&dbms_resource_path(name));
    image.set_pixel_size(pixel_size);
    image
}
