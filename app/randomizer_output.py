import os


def available_path(path):
    if not os.path.exists(path):
        return path
    root, extension = os.path.splitext(path)
    index = 2
    while os.path.exists(f"{root} ({index}){extension}"):
        index += 1
    return f"{root} ({index}){extension}"
